"""Package a version without modifying existing releases."""
import argparse
import json
from pathlib import Path
import re
import shutil
import tempfile

from gen_dataset import digest


def package(run, root, version):
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}", version):
        raise ValueError("invalid version")
    meta = json.loads((run/"run.json").read_text())
    scores = json.loads((run/"test.json").read_text())
    files = scores.pop("files")
    if set(files) != {"base-q4.gguf", "merged-q4.gguf", "adapter.gguf"} or scores["split"] != "test":
        raise ValueError("missing test results")
    name = meta["task"]
    if name not in ("router","butler","reader","extractor","multi"):
        raise ValueError("unknown adapter")
    folder = root/name/version
    folder.parent.mkdir(parents=True,exist_ok=True)
    if folder.exists():
        raise FileExistsError("version exists")
    status = "smoke" if meta["tiny"] else ("candidate" if scores["passed"] else "failed")
    manifest = dict(version=version, base_model=meta["base"], adapters=[name],
        sha256=files, eval=scores, training_data_hash=meta["hashes"]["train.jsonl"],
        inputs=meta["hashes"], status=status)
    with tempfile.TemporaryDirectory(dir=folder.parent) as tmp:
        stage = Path(tmp)/version
        stage.mkdir()
        for filename, expected in files.items():
            shutil.copyfile(run/filename, stage/filename)
            if digest(stage/filename) != expected:
                raise ValueError("artifact changed after evaluation")
        (stage/"manifest.json").write_text(json.dumps(manifest,indent=2)+"\n")
        (stage/"SHA256SUMS").write_text("".join(f"{v}  {k}\n" for k,v in files.items()))
        (stage/"CHANGELOG.md").write_text(f"# {name} {version}\n\n{status} build from {meta['base']}. Includes LoRA and merged comparison.\n")
        stage.rename(folder)
    return folder


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("run",type=Path)
    p.add_argument("root",type=Path)
    p.add_argument("version")
    print(package(**vars(p.parse_args())))
