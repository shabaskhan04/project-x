"""Convert the adapter and both comparison models on the laptop."""
import json
from pathlib import Path
import subprocess
import sys

from peft import PeftModel
from transformers import AutoModelForCausalLM, AutoTokenizer


def export(run, llama):
    meta = json.loads((run/"run.json").read_text())
    base = meta["base"]
    local = Path(base)
    if not local.is_dir():
        from huggingface_hub import snapshot_download
        local = Path(snapshot_download(base, ignore_patterns=["*.bin","*.gguf"]))
    model = AutoModelForCausalLM.from_pretrained(local)
    merged = PeftModel.from_pretrained(model, run/"adapter").merge_and_unload()
    merged.save_pretrained(run/"merged")
    AutoTokenizer.from_pretrained(local, use_fast=not meta["tiny"]).save_pretrained(run/"merged")
    for name, source in [("base",local), ("merged",run/"merged"), ("adapter",run/"adapter")]:
        script = "convert_hf_to_gguf.py"
        extras = []
        if name == "adapter":
            script = "convert_lora_to_gguf.py"
            extras = ["--base",local]
        dest = run/(name+".gguf")
        subprocess.run([sys.executable, llama/script, *extras, "--outtype","f16",
                        "--outfile",dest,source], check=True, timeout=1800)
        if not extras:
            subprocess.run(["llama-quantize",dest,run/(name+"-q4.gguf"),
                            "Q4_0" if meta["tiny"] else "Q4_K_M"], check=True, timeout=1800)


if __name__ == "__main__":
    export(*map(Path,sys.argv[1:]))
