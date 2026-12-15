"""Offline Stage 14 workflow tests. Never invoke Kaggle or a real model."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import kaggle_job as job
from eval_model import diagnostics, report, score

ROOT = Path(__file__).resolve().parents[1]


class Kaggle(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.bundle = self.root / "jarvis-training"
        (self.bundle / "data").mkdir(parents=True)
        for name in job.FILES:
            (self.bundle / "data" / name).write_text("{}")
        for key, value in dict(BASE=self.root, BUNDLE=self.bundle, RUNS=self.root,
                               KERNEL=self.root / "kernel", HOME=self.root).items():
            p = patch.object(job, key, value)
            p.start()
            self.addCleanup(p.stop)
        p = patch.object(job, "cli", side_effect=self.fake)
        self.cli = p.start()
        self.addCleanup(p.stop)
        self.push_ok = True

    def fake(self, service, action, *args, **kwargs):
        path = Path(args[args.index("-p")+1]) if "-p" in args else None
        if service == "datasets":
            if action == "metadata":
                if args[0].endswith("resume"):
                    return False, "404"
                (path / "dataset-metadata.json").write_text('{"info":{"isPrivate":true}}')
                return True, ""
            if action == "status":
                return True, "ready"
            self.assertEqual(action, "version" if kwargs["cwd"].name.endswith("training") else "create")
            self.assertIn("--dir-mode", args)
            self.assertNotIn("--public", args)
            return True, "Dataset is being created"
        if service == "config":
            return True, "- username: example\n- key: DO_NOT_LOG"
        if action == "push":
            return (True, "Kernel version 14 successfully pushed" if self.push_ok
                    else "Kernel push error: verification required DO_NOT_LOG")
        if action == "status":
            return True, 'example/jarvis-train has status "KernelWorkerStatus.COMPLETE"'
        if action == "output":
            run = path / "multi"
            (run / "checkpoint-10").mkdir(parents=True)
            (run / "checkpoint-10/trainer_state.json").write_text("{}")
            (run / "run.json").write_text('{"hashes":{}}')
            (run / "adapter").mkdir()
            for name in ("adapter_model.safetensors", "adapter_config.json"):
                (run / "adapter" / name).write_text("{}")
            return True, ""
        self.fail(f"Unexpected CLI call {service} {action}")

    def test_resume_and_download(self):
        with patch.object(job, "verify", return_value={}), patch.object(sys, "argv", ["job","--full","--resume"]):
            job.main()
        meta = json.loads((job.KERNEL / "kernel-metadata.json").read_text())
        self.assertEqual(meta["dataset_sources"], ["example/jarvis-training", "example/jarvis-resume"])
        self.assertTrue(meta["is_private"] and meta["enable_gpu"] and meta["enable_internet"])
        code = "".join(json.loads((job.KERNEL / meta["code_file"]).read_text())["cells"][1]["source"])
        compile(code, "cell", "exec")
        for text in ("fp16", "CUDA_VISIBLE_DEVICES", "/kaggle/working/multi", 'kaggle_mode="full"'):
            self.assertIn(text, code)
        self.assertTrue(any(self.root.glob("full-v14-*/multi/run.json")))
        self.assertFalse((self.root / "active.json").exists())
        self.assertNotIn("DO_NOT_LOG", (self.root / "kaggle_train.log").read_text())

    def test_verification_denied(self):
        self.push_ok = False
        with self.assertRaisesRegex(SystemExit, "verification.*Save Version") as err:
            job.push("example", "smoke", False, {})
        self.assertNotIn("DO_NOT_LOG", str(err.exception))

    def test_uncertain_push_not_retried(self):
        (self.root / "push-pending").touch()
        with patch.object(sys, "argv", ["job"]), self.assertRaisesRegex(SystemExit, "interrupted"):
            job.main()
        self.cli.assert_not_called()

    def test_failed_checkdata(self):
        for name in ("gen_dataset.py", "train_lora.py"):
            (self.bundle / name).write_bytes((job.HERE / name).read_bytes())
        (self.root / "checkdata.py").write_text("raise SystemExit(1)")
        with self.assertRaisesRegex(SystemExit, "checkdata"):
            job.verify()
        self.cli.assert_not_called()

    def test_first_upload_hidden_slug(self):
        self.cli.side_effect = [(False, "403 Forbidden"), (True, "No datasets found.\n"),
                                (True, "Dataset is being created"), (True, "ready")]
        job.upload("example", self.bundle)
        calls = self.cli.call_args_list
        self.assertIn("--mine", calls[1].args)
        self.assertEqual(calls[2].args, ("datasets", "create", "-p", ".", "--dir-mode", "zip"))
        self.assertTrue(json.loads((self.bundle / "dataset-metadata.json").read_text())["isPrivate"])

    def test_denied_metadata_needs_empty_owner_result(self):
        for listing in [(False, "403"), (True, '[{"ref":"example/jarvis-training"}]'), (True, "")]:
            self.cli.reset_mock()
            self.cli.side_effect = [(False, "403 Forbidden"), listing]
            with self.assertRaisesRegex(SystemExit, "403"):
                job.upload("example", self.bundle)
            self.assertEqual(self.cli.call_count, 2)

    def test_public_dataset_refused(self):
        for metadata in ({"isPrivate": False}, {"info": {"isPrivate": False}},
                         {"info": {}}, {"info": {"isPrivate": "true"}},
                         {"info": {"isPrivate": True}, "isPrivate": False}):
            self.cli.reset_mock()
            (self.bundle / "dataset-metadata.json").write_text(json.dumps(metadata))
            self.cli.side_effect = [(True, "")]
            with self.assertRaisesRegex(SystemExit, "private"):
                job.upload("example", self.bundle)
            self.assertEqual(self.cli.call_count, 1)

    def test_poll(self):
        self.cli.side_effect = [(False,""), (False,""), (True,'has status "running"'),
                                (True,'has status "KernelWorkerStatus.CANCEL_ACKNOWLEDGED"')]
        with patch.object(job.time, "sleep") as sleep:
            self.assertEqual(job.poll("job", job.time.time()+1000), "cancel_acknowledged")
            self.assertEqual([c.args[0] for c in sleep.call_args_list], [60,120,60])
        with self.assertRaisesRegex(SystemExit, "14-hour"):
            job.poll("job", 0)

    def test_failure_log(self):
        active = self.root / "active.json"
        active.touch()
        self.cli.side_effect = [(True,'has status "error"'),
                                (True, "\n".join(map(str,range(60)))+"\ntoken=DO_NOT_LOG")]
        with self.assertRaisesRegex(SystemExit, "Training failed"):
            job.finish(dict(ref="job", deadline=job.time.time()+60, name="error"), active)
        log = (self.root / "error/failure.log").read_text()
        self.assertEqual(len(log.splitlines()), 40)
        self.assertNotIn("DO_NOT_LOG", log)

    def test_missing_bundle_stops_before_cli(self):
        with self.assertRaisesRegex(SystemExit, "train_lora"):
            job.verify()
        self.cli.assert_not_called()


class Exam(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.run_dir = self.root / "example run"
        (self.root/"jarvis-bundle/jarvis-training/data").mkdir(parents=True)
        (self.run_dir / "adapter").mkdir(parents=True)
        for name in ("run.json","adapter/adapter_config.json","adapter/adapter_model.safetensors"):
            (self.run_dir / name).write_text("{}")
        for name in ("convert_hf_to_gguf.py", "convert_lora_to_gguf.py"):
            (self.root / name).touch()
        self.env = dict(os.environ, HOME=str(self.root), LLAMA_CPP=str(self.root),
                        PATH=f"{self.root}:{os.environ['PATH']}")
        for cmd, body in {
            "df": 'echo "${SPACE:-9000000000}"',
            "python": '''case "$1" in
            training/eval_model.py)
                [[ "$4 $5" == "--split dev" ]] || exit 3
                echo '{"split":"dev","passed":true,"json_valid":1,"groundedness":1,"vault_local":1,"tool_accuracy":'${TOOLS:-1}'}' >"$3/dev.json";;
            training/benchmark.py) exit "${BENCH:-0}";;
            training/export.py|-c) exit 0;;
            *) exec REALPY "$@";;
            esac'''.replace("REALPY", sys.executable),
            "llama-server": 'echo "$$" >>"$HOME/pids"; exec sleep 30',
            "cargo": "exit 0", "curl": "sleep 0.05",
            "kaggle": "exit 99",
        }.items():
            path = self.root / cmd
            path.write_text('#!/bin/bash\necho "$0 $*" >>"$HOME/calls"\n'+body+'\n')
            path.chmod(0o700)

    def exam(self, **kwargs):
        result = subprocess.run([ROOT/"scripts/exam.sh", self.run_dir], cwd=ROOT,
                                env=self.env | kwargs, timeout=8, capture_output=True, text=True)
        calls = (self.root / "calls").read_text()
        self.assertNotIn("--split test", calls)
        self.assertNotIn("manifest.py", calls)
        if (self.root / "pids").exists():
            for pid in (self.root / "pids").read_text().splitlines():
                with self.assertRaises(ProcessLookupError):
                    os.kill(int(pid), 0)
        return result

    def test_success(self):
        r = self.exam()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("manifest.py", r.stdout)
        self.assertEqual((self.root / "calls").read_text().count("--split dev"), 2)

    def test_low_disk(self):
        self.assertIn("8 GiB", self.exam(SPACE="500").stderr)
        self.assertFalse((self.root / "pids").exists())

    def test_gates(self):
        result = self.exam(TOOLS="0.89")
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn("manifest.py", result.stdout)
        self.assertIn("Dev gates failed", (self.run_dir / "exam.txt").read_text())

    def test_cleanup(self):
        self.assertEqual(self.exam(BENCH="12").returncode, 12)

    def test_dry_runs(self):
        for name, args in (("exam", [self.run_dir]), ("kaggle_train", ["--smoke","--resume"])):
            proc = subprocess.run([ROOT/f"scripts/{name}.sh", "--dry-run", *args],
                                  env=self.env, capture_output=True, text=True, check=True)
            self.assertIn("dev" if name == "exam" else "jarvis-resume", proc.stdout)
        self.assertFalse((self.root/"pids").exists())
        self.assertFalse((self.root/"jarvis-runs").exists())

    def test_diagnostics(self):
        rows = [dict(task="router",answer='{"tool":"vault_get","args":{"label":"fixture"}}')]*25
        outputs = ["DO_NOT_LOG"]*25
        c = {"tools":{"vault_get":["label"]}}
        path = self.root / "report"
        report(path, score(rows, outputs, 1, c), diagnostics(rows, outputs, c))
        text = path.read_text()
        self.assertIn("router/vault_get", text)
        self.assertEqual(text.count("  row "),20)
        self.assertNotIn("DO_NOT_LOG", text)
