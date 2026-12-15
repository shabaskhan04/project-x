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


def package(root, abi, target):
    arch = target.split("-")[0]
    shutil.copytree("release", root, dirs_exist_ok=True)
    for path in sorted(Path("docs").rglob("*")):
        if path.is_file():
            (root / path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(path, root / path)
    for path in sorted(Path("scripts").glob("*")):
        if path.is_file():
            (root / "scripts").mkdir(parents=True, exist_ok=True)
            shutil.copy(path, root / "scripts" / path.name)
    shutil.copy("tools/probe.sh", root)
    shutil.copy("tools/sources.sha256", root)
    watchdog = Path("scripts/jarvis-watchdog.sh").read_text()
    (root / "watchdog.sh").write_text(watchdog.replace("cd /data/adb/jarvis || exit 1", "")
                                    .replace("./jarvisd services.toml", "current/jarvisd services.toml"))
    (root / "ABI").write_text(abi + "\n")
    (root / "sbom.json").write_text(json.dumps(dict(cargo=packages, native={
        "llama.cpp": "b5046", "whisper.cpp": "v1.7.5", "espeak-ng": "1.52.0"}), sort_keys=True))
    native = Path("target/native") / abi
    rust = Path("target") / target / "release"
    for name, src in {
        "jarvis-cli": rust / "jarvis", "jarvisd": rust / "jarvisd",
        "llama-server": native / "llama.cpp/bin/llama-server",
        "llama-embedding": native / "llama.cpp/bin/llama-embedding",
        "whisper": native / "whisper.cpp/bin/whisper-cli",
        "espeak-ng": native / "espeak-ng/src/espeak-ng",
    }.items():
        subprocess.run([strip, "-o", root / name, src], check=True)
        (root / name).chmod(0o755)
    for engine in ("llama.cpp", "whisper.cpp", "espeak-ng"):
        for path in (Path("target/j16") / engine).glob("COPYING*" if engine == "espeak-ng" else "LICENSE"):
            shutil.copy(path, root / f"{engine}-{path.name}")
    shutil.copytree("target/speech/espeak-ng-data", root / "espeak-ng-data",
                    ignore=lambda _, names: [n for n in names if n.endswith("_dict") and n != "en_dict"])
    (root / "SHA256SUMS").write_text("".join(f"{h}  {n}\n" for n, h in hashes(root).items()))
    (root / "manifest.json").write_text(json.dumps(hashes(root), sort_keys=True))
    archive = Path(f"dist/jarvis-{version}-{arch}.tar.zst")
    subprocess.run(["tar", "--sort=name", "--mtime=@0", "--owner=0", "--group=0",
                    "--mode=u+rwX,go+rX,go-w", "-I", "zstd -T1", "-cf", archive,
                    "-C", root, "."], check=True)
    print(hashlib.sha256(archive.read_bytes()).hexdigest(), archive)


for pair in (("arm64-v8a", "aarch64-linux-android"), ("armeabi-v7a", "armv7-linux-androideabi")):
    with tempfile.TemporaryDirectory(dir="target") as directory:
        package(Path(directory), *pair)
