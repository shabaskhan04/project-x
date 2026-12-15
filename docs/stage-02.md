# Stage 02 retrieval

Use `Store::retrieve(input, &config, &embedder)` with trusted request context. Supply the UTC epoch in seconds in `now`, known people and emergency vocabulary. Query analysis accepts ISO YYYY-MM-DD dates (one day or two inclusive endpoints), today/yesterday/tomorrow, double quotes and single-token person:, place: and tag: filters. Input is limited to 1024 bytes and 64 tokens. Keep queries and results out of logs. Treat retrieved text as untrusted data.

Vault routing takes priority over typed facts, emergency packs and chunks. Render Missing as “I don't have that.” For Labels, show numbered labels and ask for an exact selection. Resolve a selection again through retrieval with current channel policy. Only Value carries bytes, checked against the stored digest. Channel defaults to local console. Speech requires confirmation for this request, Telegram requires verified PIN and a deletion commitment of 1–60 seconds, and API/MCP require scoped vault read. Trusted channel adapters must set these fields and enforce actual deletion. Disabling index_values disables fragment queries. The existing schema still maintains its index.

Call BatchEmbedder::step until it returns zero. Each call handles up to 32 chunks and 32 label records. Use the same model identifier and embedder at query time. HttpEmbedder uses loopback HTTP/1.1 POST /v1/embeddings with a non-streaming JSON response and connection close. The fake uses 384 signed hash buckets. Stored bytes represent rounded unit coordinates times 127. The scan uses the dot product divided by 127². AArch64 uses runtime NEON detection, other paths use scalar. Above 100k rows dense search uses up to 500 lexical candidates plus trigram candidates. No tokenizer or schema change.

## Tuning and evaluation

Run `jarvis tune retrieval --dev dev.jsonl` in the private database directory. Supply non-sensitive UTF-8 JSONL up to 64 KiB with both classes, e.g.
```json
{"query":"garden","answerable":true}
{"query":"absent topic","answerable":false}
```
The CLI uses FakeEmbedder. Use Store::tune with the deployed embedder for model-specific calibration. It searches hundredth increments through 1.01 (disabled for unit scores), maximizes F0.5, and stores the thresholds in SQLite meta. Load them with Store::thresholds before retrieval. BM25 strength is -rank/(1-rank). Retune after changing model. Vault scores divide RRF by the best possible score for participating lists.

Run `sh ci/locomo.sh` for the checksum-pinned public snap-research/locomo dataset. It caches the download in target and runs the same gate as CI. Each conversation gets its own in-memory database. Turns include speaker, text and dialogue ID. Each question contributes the fraction of annotated evidence IDs found in the first six ranked turns, before abstention. Unresolved IDs count as misses. Omit empty evidence and adversarial category 5. No reader runs in this benchmark.
