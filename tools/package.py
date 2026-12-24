"""Laptop packager. Normalize tar metadata and include the locked dependency inventory."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib

strip = Path(os.environ["ANDROID_NDK_HOME"]) / "toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-strip"
packages = tomllib.loads(Path("Cargo.lock").read_text())["package"]
version = next(p["version"] for p in packages if p["name"] == "jarvis-gateway")


def hashes(root):
    return {str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in sorted(root.rglob("*")) if p.is_file()}


def archive(root, name):
    path = Path("dist") / name
    subprocess.run(["tar", "--sort=name", "--mtime=@0", "--owner=0", "--group=0",
                    "--mode=u+rwX,go+rX,go-w", "-I", "zstd -T1", "-cf", path,
                    "-C", root, "."], check=True)
    print(hashlib.sha256(path.read_bytes()).hexdigest(), path)
    return path


def seal(root):
    (root / "SHA256SUMS").write_text("".join(f"{h}  {n}\n" for n, h in hashes(root).items()))
    (root / "manifest.json").write_text(json.dumps(hashes(root), sort_keys=True))


def copy_docs(root, only=None):
    for path in sorted(Path("docs").rglob("*")):
        if not path.is_file():
            continue
        if only is not None and not str(path).startswith(only):
            continue
        (root / path).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(path, root / path)


def package_primary(root, abi, target):
    arch = target.split("-")[0]
    shutil.copytree("release", root, dirs_exist_ok=True)
    # Local conversational model profiles belong only to the optional add-on.
    shutil.rmtree(root / "profiles", ignore_errors=True)
    copy_docs(root)
    for path in sorted(Path("scripts").glob("*")):
        if path.is_file():
            (root / "scripts").mkdir(parents=True, exist_ok=True)
            shutil.copy(path, root / "scripts" / path.name)
    for example in sorted(Path("deploy/cortex").glob("*.env.example")):
        (root / "deploy/cortex").mkdir(parents=True, exist_ok=True)
        shutil.copy(example, root / "deploy/cortex" / example.name)
    shutil.copy("tools/probe.sh", root)
    shutil.copy("tools/sources.sha256", root)
    shutil.copy("tools/setup-wizard.sh", root / "setup-wizard.sh")
    (root / "setup-wizard.sh").chmod(0o755)
    shutil.copy("tools/unified-install.sh", root / "unified-install.sh")
    (root / "unified-install.sh").chmod(0o755)
    watchdog = Path("scripts/jarvis-watchdog.sh").read_text()
    (root / "watchdog.sh").write_text(watchdog.replace("cd /data/adb/jarvis || exit 1", "")
                                    .replace("./jarvisd services.toml", "current/jarvisd services.toml"))
    (root / "ABI").write_text(abi + "\n")
    (root / "sbom.json").write_text(json.dumps(dict(cargo=packages, native={
        "whisper.cpp": "v1.7.5", "espeak-ng": "1.52.0",
        "local_inference": "separate optional add-on"}, scope="primary"), sort_keys=True))
    native = Path("target/native") / abi
    rust = Path("target") / target / "release"
    for name, src in {
        "jarvis-cli": rust / "jarvis", "jarvisd": rust / "jarvisd",
        "whisper": native / "whisper.cpp/bin/whisper-cli",
        "espeak-ng": native / "espeak-ng/src/espeak-ng",
    }.items():
        subprocess.run([strip, "-o", root / name, src], check=True)
        (root / name).chmod(0o755)
    for engine in ("whisper.cpp", "espeak-ng"):
        for path in (Path("target/j16") / engine).glob("COPYING*" if engine == "espeak-ng" else "LICENSE"):
            shutil.copy(path, root / f"{engine}-{path.name}")
    shutil.copytree("target/speech/espeak-ng-data", root / "espeak-ng-data",
                    ignore=lambda _, names: [n for n in names if n.endswith("_dict") and n != "en_dict"])
    seal(root)
    archive(root, f"jarvis-{version}-{arch}.tar.zst")


def package_local_inference(root, abi, target):
    """Optional local R1/llama.cpp add-on. Standard installs never need it."""
    arch = target.split("-")[0]
    (root / "ABI").write_text(abi + "\n")
    (root / "sbom.json").write_text(json.dumps(dict(
        addon="local-inference",
        native={"llama.cpp": "b5046", "profile": "profiles/s1.toml", "abi": abi},
        note="optional; not installed or started by default"), sort_keys=True))
    native = Path("target/native") / abi
    for name, src in {
        "llama-server": native / "llama.cpp/bin/llama-server",
        "llama-embedding": native / "llama.cpp/bin/llama-embedding",
    }.items():
        subprocess.run([strip, "-o", root / name, src], check=True)
        (root / name).chmod(0o755)
    for path in Path("target/j16/llama.cpp").glob("LICENSE*"):
        shutil.copy(path, root / f"llama.cpp-{path.name}")
    (root / "profiles").mkdir(parents=True, exist_ok=True)
    shutil.copy("release/profiles/s1.toml", root / "profiles/s1.toml")
    shutil.copy("release/fetch-models", root / "fetch-models")
    (root / "fetch-models").chmod(0o755)
    (root / "README-local-inference.md").write_text(
        "# Optional local inference add-on\n\n"
        "The standard Primary and Cortex packages do not need this add-on. "
        "Install it only when you want on-device llama.cpp inference or a local "
        "embedding server.\n\n"
        "1. Unpack this archive to `/data/adb/jarvis/current-addon` (or beside "
        "the installed release) and verify `sha256sum -c SHA256SUMS`.\n"
        "2. Copy or download a GGUF model into `models/` with `fetch-models` "
        "(SHA-256 required), for example `models/chat.gguf` for `profiles/s1.toml`.\n"
        "3. Register it explicitly with `jarvis models add ...` (see docs/providers.md) "
        "or start `llama-server --host 127.0.0.1 --port 8090 -m models/chat.gguf`.\n"
        "4. Set routing to `local_preferred` or `offline_only` to use it. "
        "`automatic` is cloud-first and does not start a local model.\n\n"
        "No model file is included in this archive.\n")
    seal(root)
    archive(root, f"jarvis-local-inference-{version}-{arch}.tar.zst")


def package_cortex(root, abi, target):
    """Separate Project X Cortex (Device B) archive: cortexd, tools and configs."""
    arch = target.split("-")[0]
    copy_docs(root, only="docs/cortex/")
    for example in sorted(Path("deploy/cortex").glob("*.env.example")):
        (root / "deploy/cortex").mkdir(parents=True, exist_ok=True)
        shutil.copy(example, root / "deploy/cortex" / example.name)
    (root / "scripts").mkdir(parents=True, exist_ok=True)
    shutil.copy("scripts/cortex-android-install.sh", root / "scripts/cortex-android-install.sh")
    shutil.copy("tools/setup-wizard.sh", root / "setup-wizard.sh")
    (root / "setup-wizard.sh").chmod(0o755)
    shutil.copy("tools/unified-install.sh", root / "unified-install.sh")
    (root / "unified-install.sh").chmod(0o755)
    (root / "ABI").write_text(abi + "\n")
    (root / "sbom.json").write_text(json.dumps(dict(cargo=packages, scope="cortex"), sort_keys=True))
    rust = Path("target") / target / "release"
    for name, src in {"cortexd": rust / "cortexd", "cortex-bench": rust / "cortex-bench"}.items():
        subprocess.run([strip, "-o", root / name, src], check=True)
        (root / name).chmod(0o755)
    # Startup script for a rooted Android boot service or manual start.
    (root / "start-cortex.sh").write_text(
        "#!/system/bin/sh\n"
        "# Start Project X Cortex (Device B). Source cortex.env first (see deploy/cortex/cortex.env.example).\n"
        "set -eu\n"
        "DIR=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n"
        "CORTEX_DB=\"${CORTEX_DB:-$DIR/state/cortex.db}\"\n"
        "CORTEX_GRAPH=\"${CORTEX_GRAPH:-$DIR/state/graph.db}\"\n"
        "CORTEX_MAIN=\"${CORTEX_MAIN:-$DIR/state/main.db}\"\n"
        "CORTEX_ADDR=\"${CORTEX_ADDR:-0.0.0.0:9844}\"\n"
        "mkdir -p \"$(dirname \"$CORTEX_DB\")\" \"$(dirname \"$CORTEX_GRAPH\")\" \"$(dirname \"$CORTEX_MAIN\")\"\n"
        "cd \"$DIR\"\n"
        "exec \"$DIR/cortexd\" extension --db \"$CORTEX_DB\" --graph \"$CORTEX_GRAPH\" --main \"$CORTEX_MAIN\" \"$CORTEX_ADDR\"\n")
    (root / "start-cortex.sh").chmod(0o755)
    seal(root)
    archive(root, f"jarvis-cortex-{version}-{arch}.tar.zst")


Path("dist").mkdir(exist_ok=True)
for pair in (("arm64-v8a", "aarch64-linux-android"), ("armeabi-v7a", "armv7-linux-androideabi")):
    with tempfile.TemporaryDirectory(dir="target") as directory:
        package_primary(Path(directory), *pair)
    with tempfile.TemporaryDirectory(dir="target") as directory:
        package_cortex(Path(directory), *pair)
    with tempfile.TemporaryDirectory(dir="target") as directory:
        package_local_inference(Path(directory), *pair)
