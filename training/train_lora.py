import argparse
import json
from pathlib import Path

import torch
from peft import LoraConfig, get_peft_model
from transformers import (AutoModelForCausalLM, AutoTokenizer, LlamaConfig,
                          LlamaForCausalLM, LlamaTokenizer, Trainer,
                          TrainingArguments, set_seed)
from transformers.trainer_utils import get_last_checkpoint
from gen_dataset import compact, digest, validate, SIZES


def tiny_base(path, rows, schema):
    import sentencepiece as sp
    path.mkdir(exist_ok=True)
    sp.SentencePieceTrainer.train(sentence_iterator=iter(
        list(schema["system"].values()) + [compact(r["data"])+r["answer"] for r in rows]),
        model_prefix=str(path/"tokenizer"), vocab_size=384, model_type="bpe",
        byte_fallback=True, minloglevel=2)
    tok = LlamaTokenizer(vocab_file=str(path/"tokenizer.model"), legacy=True)
    tok.chat_template = ("{{ bos_token }}{% for m in messages %}{{ m['content'] }}"
                         "{% if m['role']=='assistant' %}{{ eos_token }}"
                         "{% else %}{{ '\\n' }}{% endif %}{% endfor %}")
    tok.save_pretrained(path)
    model = LlamaForCausalLM(LlamaConfig(vocab_size=len(tok), hidden_size=64,
        intermediate_size=128, num_hidden_layers=2, num_attention_heads=4,
        num_key_value_heads=4, max_position_embeddings=1024, tie_word_embeddings=False))
    model.save_pretrained(path)


def train(data, out, task, base, tiny, hub=None, *, kaggle_mode=None):
    set_seed(14)
    schema = json.loads((data/"schema.json").read_text())
    rows = [json.loads(line) for line in (data/"train.jsonl").read_text().splitlines()]
    for row in rows:
        validate(schema, row)
    if task != "multi":
        rows = [r for r in rows if r["task"] == task]
    out.mkdir(parents=True, exist_ok=True)
    if tiny:
        torch.set_num_threads(2)
        base = str((out/"base").resolve())
        if not Path(base).exists():
            tiny_base(Path(base), rows, schema)
    meta = dict(task=task, base=base, tiny=tiny,
                hashes={f:digest(data/f) for f in ["schema.json","train.jsonl","dev.jsonl","test.jsonl"]})
    state = out/"run.json"
    if state.exists() and json.loads(state.read_text()) != meta:
        raise ValueError("incompatible checkpoint")
    state.write_text(compact(meta))
    tok = AutoTokenizer.from_pretrained(base, use_fast=not tiny)
    tok.pad_token = tok.eos_token
    model = AutoModelForCausalLM.from_pretrained(base)
    model.config.use_cache = False
    examples = []
    for r in rows:
        messages = [dict(role="system",content=schema["system"][r["task"]]),
                    dict(role="user",content=compact(r["data"]))]
        prefix = tok.apply_chat_template(messages, add_generation_prompt=True)
        full = tok.apply_chat_template(messages+[dict(role="assistant",content=r["answer"])])
        if full[:len(prefix)] != prefix or not len(prefix) < len(full) <= 1024:
            raise ValueError("incompatible chat template or length")
        examples.append(dict(input_ids=full, labels=[-100]*len(prefix)+full[len(prefix):]))

    def batch(items):
        width = max(len(x["input_ids"]) for x in items)
        return {k:torch.tensor([x[k]+[pad]*(width-len(x[k])) for x in items])
                for k,pad in [("input_ids",tok.pad_token_id),("labels",-100)]}

    if tiny and not (out/"base"/"pretrained").exists():
        # Initialise the random vocabulary and output head on train only.
        warm = TrainingArguments(output_dir=str(out/"warm"), use_cpu=True,
            per_device_train_batch_size=8, learning_rate=.004, max_steps=500,
            save_strategy="no", report_to="none", disable_tqdm=True,
            dataloader_pin_memory=False, seed=14)
        Trainer(model=model, args=warm, train_dataset=examples, data_collator=batch).train()
        model.save_pretrained(base)
        (Path(base)/"pretrained").touch()
    model = get_peft_model(model, LoraConfig(r=16, lora_alpha=32,
        task_type="CAUSAL_LM", target_modules="all-linear"))
    bf = not kaggle_mode and not tiny and torch.cuda.is_available() and torch.cuda.is_bf16_supported()
    smoke = kaggle_mode == "smoke"
    args = TrainingArguments(output_dir=str(out), use_cpu=tiny, bf16=bf,
        fp16=not tiny and torch.cuda.is_available() and not bf,
        per_device_train_batch_size=8 if tiny else 2,
        gradient_accumulation_steps=1 if tiny else 8, learning_rate=.003 if tiny else .0002,
        num_train_epochs=3, max_steps=350 if tiny else (20 if smoke else -1),
        save_steps=10 if smoke else 100,
        save_total_limit=2, logging_steps=50, report_to="none", disable_tqdm=True,
        dataloader_pin_memory=not tiny, seed=14)
    trainer = Trainer(model=model, args=args, train_dataset=examples, data_collator=batch)
    trainer.train(resume_from_checkpoint=get_last_checkpoint(str(out)))
    model.save_pretrained(out/"adapter")
    if hub:
        model.push_to_hub(hub, private=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("data", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--task", choices=[*SIZES,"multi"], default="multi")
    p.add_argument("--base", default="Qwen/Qwen2.5-0.5B-Instruct")
    p.add_argument("--tiny", action="store_true")
    p.add_argument("--hub")
    train(**vars(p.parse_args()))
