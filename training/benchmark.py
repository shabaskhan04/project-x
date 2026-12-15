"""Run on an isolated server started with one adapter. No owner inputs."""
from statistics import median
from eval_model import request

if __name__ == "__main__":
    adapters = request("/lora-adapters")
    if len(adapters) != 1 or adapters[0]["scale"] != 1:
        raise ValueError("expected one active LoRA")
    rates = {0: [], 1: []}
    for i in range(6):
        for scale in (0, 1):
            response = request("/completion", dict(prompt="Synthetic benchmark", n_predict=128,
                ignore_eos=True, cache_prompt=False, temperature=0,
                lora=[dict(id=adapters[0]["id"], scale=scale)]))
            timing = response["timings"]
            if timing["predicted_n"] != 128:
                raise ValueError("short benchmark")
            if i:
                rates[scale].append(timing["predicted_per_second"])
    base, active = map(median, rates.values())
    print(f"base {base:.2f} tok/s, adapter {active:.2f} tok/s, penalty {100*(1-active/base):.2f}%")
