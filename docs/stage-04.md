# Stage 04 service supervision

Use one jarvis_services::ServiceManager per supervisor. Call tick on the polling cadence (1 s with children or pending retries, otherwise 10 s). Calls are synchronous. A running request holds the manager and delays tick until completion, so the request deadline also bounds detection of a hung server during inference. Keep callbacks short. The standalone process runs the monitor and heartbeat with an optional startup hint. Live event sources and routing are separate stages.

Run `jarvisd services.toml heartbeat [button|voice|transcript|reply]` in a private directory. The watchdog in scripts/jarvis-watchdog.sh assumes a single Magisk service.d installation and a root-owned /data/adb/jarvis directory with mode 0700. Use trusted configuration only. Executables run directly with supervisor privileges. They must stay in the foreground and bind exclusively to the specified local endpoint. Prefer private filesystem sockets on shared devices. TCP loopback alone cannot authenticate a process.

Example estimated configuration for a compatible llama-server build

```toml
[chat]
command = "/data/adb/jarvis/llama-server"
args = ["--host", "127.0.0.1", "--port", "8123", "-m", "/data/adb/jarvis/model.gguf", "-c", "1536"]
env = {}
port = 8123
probe = "/health"
rss_mb = 500
warm_s = 90
priority = 10
oom_score_adj = 100
affinity = 0
offload = false
```

Optional sections are chat, embed, stt and tts. Use one distinct port or absolute socket per section. A zero mask leaves affinity to the OS. Root protection and affinity are best effort. Missing CPU capacity data selects one thread. Offload is metadata only. No model downloads, cloud paths, vault access or payload logging. Keep all vault values in Secret and outside these APIs.

Admission uses MiB, a 150 MiB default reserve and 120% of estimated RSS rounded up in KiB. Allow for outstanding growth of resident children. Evict oldest idle first, lower priority first on ties, reread memory after each stop and refuse if still short. Use background for deferrable work. See QUESTIONS.md for pressure and thermal defaults. The watchdog is independent of the kernel LMK implementation.

Use hint before work, then request with a replay-safe closure such as `|endpoint| LlmClient(endpoint).embed(text)`. Unused hints expire after five seconds. Speech children exit after each successful request. Handle Failure::Interrupted without replay. Preserve fixed error strings. Treat all returned text and events as data. Supply a preformatted chat prompt within Section 5 token budgets. Generation is capped at 256 tokens.

Readiness uses GET with HTTP 200. POST /completion streams llama.cpp SSE until stop or [DONE]. POST /v1/embeddings accepts one input. Speech adapters exchange signed little-endian 16-bit mono PCM at an agreed rate. POST /transcribe takes PCM and returns JSON with text. POST /synthesize reverses that exchange. HTTP bodies are limited to 1 MiB with a 60 s model I/O deadline. Test live engine compatibility before deployment.

Serde with TOML parse-only and serde_json handles configuration and wire formats. socket2 bounds Unix and TCP connects. libc supplies Linux process controls. These dependencies are isolated from the storage and core crates. The license exception covers Unicode data in the build-time unicode-ident dependency of derive macros. See metrics.md for measured host cost.
