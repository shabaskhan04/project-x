import json
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
WORKER = HERE / "worker.py"


def git(repo, *args):
    env = os.environ.copy()
    env.update(
        {
            "GIT_AUTHOR_NAME": "Test",
            "GIT_AUTHOR_EMAIL": "test@localhost",
            "GIT_COMMITTER_NAME": "Test",
            "GIT_COMMITTER_EMAIL": "test@localhost",
        }
    )
    subprocess.run(["git", "-C", str(repo), *args], check=True, env=env, stdout=subprocess.DEVNULL)


class WorkerTest(unittest.TestCase):
    def setUp(self):
        self.tmp = pathlib.Path(tempfile.mkdtemp(prefix="worker-test-"))
        self.repo = self.tmp / "repo"
        self.repo.mkdir()
        git(self.repo, "init", "-q")
        (self.repo / "app.txt").write_text("hello\n")
        git(self.repo, "add", "app.txt")
        git(self.repo, "commit", "-q", "-m", "base")
        self.head = subprocess.check_output(
            ["git", "-C", str(self.repo), "rev-parse", "HEAD"], text=True
        ).strip()

    def tearDown(self):
        import shutil

        shutil.rmtree(self.tmp, ignore_errors=True)

    def run_worker(self, job):
        job_path = self.tmp / "job.json"
        out = self.tmp / "out"
        job_path.write_text(json.dumps(job))
        proc = subprocess.run(
            [sys.executable, str(WORKER), "--job", str(job_path), "--out", str(out)],
            capture_output=True,
            text=True,
            timeout=60,
        )
        report = json.loads((out / "report.json").read_text()) if (out / "report.json").exists() else None
        return proc, report, out

    def backend(self, body):
        return [sys.executable, "-c", body]

    def test_patch_tests_and_cleared_credentials(self):
        host_secret = self.tmp / "host-secret.txt"
        host_secret.write_text("unrelated host file\n")
        backend = self.backend(
            "import os, pathlib, sys\n"
            "assert 'SUPABASE_TOKEN' not in os.environ\n"
            "assert 'JARVIS_BOT_TOKEN' not in os.environ\n"
            "assert not os.path.exists(%r)\n"
            "assert os.getcwd() == '/work'\n"
            "assert os.environ['HOME'] == '/tmp/home'\n"
            "sys.stdin.read()\n"
            "p = pathlib.Path('app.txt')\n"
            "p.write_text(p.read_text() + 'changed\\n')\n"
            "pathlib.Path('new.txt').write_text('new\\n')\n"
            % str(host_secret)
        )
        env_backup = os.environ.get("SUPABASE_TOKEN")
        os.environ["SUPABASE_TOKEN"] = "must-not-leak"
        try:
            proc, report, out = self.run_worker(
                {
                    "repo": str(self.repo),
                    "base": self.head,
                    "task": "update the app",
                    "backend": backend,
                    "tests": [[sys.executable, "-c", "assert open('app.txt').read().endswith('changed\\n')"]],
                    "network": True,
                }
            )
        finally:
            if env_backup is None:
                os.environ.pop("SUPABASE_TOKEN", None)
            else:
                os.environ["SUPABASE_TOKEN"] = env_backup
        self.assertEqual(proc.returncode, 0, proc.stderr + proc.stdout)
        self.assertEqual(report["status"], "passed")
        self.assertIn("app.txt", report["changed_files"])
        self.assertIn("new.txt", report["changed_files"])
        diff = (out / "patch.diff").read_text()
        self.assertIn("+changed", diff)
        self.assertIn("+new", diff)
        self.assertEqual(report["tests"][0]["returncode"], 0)
        # The source repo is unchanged and no push happened.
        self.assertEqual((self.repo / "app.txt").read_text(), "hello\n")
        self.assertEqual(
            subprocess.check_output(["git", "-C", str(self.repo), "rev-parse", "HEAD"], text=True).strip(),
            self.head,
        )

    def test_task_placeholder_and_failing_test(self):
        backend = self.backend(
            "import pathlib, sys\n"
            "assert 'fix the bug' in ' '.join(sys.argv)\n"
            "pathlib.Path('app.txt').write_text('fixed\\n')\n"
        )
        proc, report, out = self.run_worker(
            {
                "repo": str(self.repo),
                "task": "fix the bug",
                "backend": backend + ["{task}"],
                "tests": [[sys.executable, "-c", "raise SystemExit(3)"]],
                "network": True,
            }
        )
        self.assertEqual(proc.returncode, 1)
        self.assertEqual(report["status"], "failed")
        self.assertIn("test failed", report["error"])
        self.assertEqual(report["tests"][0]["returncode"], 3)
        self.assertTrue((out / "report.json").exists())

    def test_network_denied_by_default_and_filesystem_isolated(self):
        sentinel = self.tmp / "host-only.txt"
        sentinel.write_text("unrelated host file\n")
        backend = self.backend(
            "import os, pathlib, socket\n"
            "assert not os.path.exists(%r)\n"
            "assert not os.path.exists('/workspace')\n"
            "s = socket.socket(); s.settimeout(1)\n"
            "try:\n"
            "    s.connect(('1.1.1.1', 80))\n"
            "    raise AssertionError('network reachable')\n"
            "except OSError:\n"
            "    pass\n"
            "finally:\n"
            "    s.close()\n"
            "pathlib.Path('app.txt').write_text('offline\\n')\n"
            % str(sentinel)
        )
        proc, report, _ = self.run_worker(
            {
                "repo": str(self.repo),
                "task": "offline sandbox check",
                "backend": backend,
                "tests": [[sys.executable, "-c", "assert open('app.txt').read().strip() == 'offline'"]],
            }
        )
        self.assertEqual(proc.returncode, 0, proc.stderr + proc.stdout)
        self.assertEqual(report["status"], "passed")
        self.assertEqual((self.repo / "app.txt").read_text(), "hello\n")

    def test_rejects_bad_job_and_network_without_isolation(self):
        proc, report, _ = self.run_worker({"repo": "relative", "task": "x"})
        self.assertEqual(proc.returncode, 2)
        self.assertIsNone(report)
        proc, report, _ = self.run_worker(
            {"repo": str(self.repo), "base": "no-such-commit", "task": "x", "network": True}
        )
        self.assertEqual(proc.returncode, 1)
        self.assertEqual(report["status"], "failed")
        self.assertIn("checkout failed", report["error"])


if __name__ == "__main__":
    unittest.main()
