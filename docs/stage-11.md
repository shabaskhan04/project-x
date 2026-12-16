# Stage 11 cluster

**Status:** the pairing protocol, TLS transport, health probe and `jarvisd
cluster` adapters are implemented and host-tested. The gateway chat path is not
wired to `Cluster::call` yet, and the Android package has no boot service for
cluster extension mode. A second A10 is not ready as a daily computing node.

Use a private working directory per node (0700, umask 077). Keep the database, vault, Telegram and scheduling on A. B needs only Stage 4 services, model files and its own cluster identity. Disable model request logging and persistence. No cloud transport participates.

## Manual pairing

Generate each identity independently on a trusted host with OpenSSL. Install only its own node.der and key.der on each node. Never distribute the private keys to the peer.

```sh
umask 077
openssl req -x509 -newkey ed25519 -nodes -days 365 -subj /CN=jarvis.local -addext subjectAltName=DNS:jarvis.local -addext basicConstraints=critical,CA:FALSE -keyout key.pem -outform DER -out node.der
openssl pkcs8 -topk8 -nocrypt -in key.pem -outform DER -out key.der
sha256sum node.der
```

Exchange public certificates as pending.der. Compare each pending.der SHA-256 with the other owner's node.der digest over a trusted channel. Generate one shared random code with `openssl rand 32 >jarvis-pair.code` and securely provision the same file on both nodes immediately. Both copies are consumed. Start B with `jarvisd cluster extension B_IP:9843`, then run `jarvisd cluster pair B_IP:9843` on A within five minutes. Replace B_IP with the manual LAN address. TLS 1.3 verifies certificate validity, server name and exact leaf DER in both directions. Pairing promotes pending.der to peer.der. On failure restart with fresh pairing material.

Use `jarvisd cluster health B_IP:9843` for a heartbeat. Run the gateway build of `jarvis nodes remove` in each node directory to revoke local trust for subsequent connections and discard pending material. Stop the listener first to interrupt in-flight work. Re-pair for rotation.

## Inference

Provide a Stage 4 services.toml on both nodes. Set `offload=true` per shared role and specify `model_file` to check file presence for file-backed services. Without a file path the report advertises configured services and startup probes check readiness. Use matching models and protocols. Roles map to chat (LLM completion with streaming enabled), embed, stt, tts and rerank (/rerank). Only configure tier2 on B after a successful benchmark and set benchmark_passed=true. Hard offline chat can then use it exclusively. Other services restart on demand.

Use Cluster::call around Stage 4 clients with a retry-safe inference closure. Only trusted primary code classifies requests. Use Sensitive for private, vault-adjacent or uncertain inputs. Never submit vault values to inference. Public and HardOffline permit transfer. Every eligible request probes B. Missing battery or temperature on B prevents offload. Admission uses the governor reserve and model margin, battery ≥20%, temperature ≤40°C, and local preference on equal estimated cost. Chat delivery waits for a complete result. Transport or inference failure falls back locally.

The primary adapter `jarvisd cluster primary B_IP:9843` accepts trusted newline JSON on stdin. Each object contains role, policy (sensitive, public or hardoffline), and data (an array of request bytes for the corresponding Stage 4 endpoint). It returns a JSON byte array or null on service failure. Chat bytes encode a JSON event array. RPC frames are limited to 1 MiB. Use a private pipe. Never expose this adapter to external callers or let model output select policy.

## Host verification

Build jarvisd and the gateway CLI separately because the storage utility also uses the jarvis binary name. ci/cluster.sh needs Linux Docker, python:3.13-slim and OpenSSL supporting explicit validity dates. Python is only the host test fixture. The service crate shares the workspace rustls ring backend to avoid adding a separate crypto stack.
