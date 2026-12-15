# Stage 2: Retrieval

> Session brief. Read first: `AGENTS.md`, `docs/PROGRESS.md`, then spec Sections 7, 8 in `docs/spec/JARVIS_CORE_SPEC.md`.
> Implement ONLY this stage. Test-first. Stop when the acceptance tests below pass.

**Goal:** implement Section 8 completely, with the harness.

**Deliverables:** query analysis; BM25, trigram and dense retrievers; int8 quantisation and NEON/scalar dot product; RRF; boosts; abstention gate; vault retrieval; the **needle test**, **LoCoMo-lite** converter and metrics; threshold-tuning tool (`jarvis tune retrieval --dev dev.jsonl`).

**Details**
- `Embedder` trait with `HttpEmbedder` (llama.cpp embedding endpoint) and `FakeEmbedder` (deterministic hash-based vectors, so tests need no model) and `BatchEmbedder` for ingestion.
- Candidate set for dense scan = rows passing filters; for huge corpora add a bounded pre-filter by BM25 top-500 union.
- The tokenizer settings (`unicode61` vs `trigram`) are part of the schema version; changing them requires a reindex job.
- **Code-token handling:** codes are searched through trigram and exact paths only; their dense similarity is ignored.

**Acceptance:** needle-test gates in Section 8.5 (100% top-1 exact on the vault, 0 wrong-value, correct absence); LoCoMo-lite recall@k reported per category (record the numbers; set a regression floor at the first measured value minus 1 point); dense scan equals scalar reference bit-for-bit; 100k-chunk scan timing recorded.

**Device checks:** scan time and BM25 time at 20k/100k chunks on the A10; page-cache pressure when the LLM is also resident.

---

## Session checklist (do not skip)
- [ ] Re-read the safety invariants in `AGENTS.md`.
- [ ] Write the acceptance tests listed above (they must fail before the code exists, where practical).
- [ ] Implement until `scripts/check.sh` is green.
- [ ] Add every item under "Deferred device checks" to `docs/device-checklist.md`.
- [ ] Record measured numbers (if any) in `docs/metrics.md`.
- [ ] Put ambiguities in `docs/QUESTIONS.md` with the safe default you chose.
- [ ] Update `docs/PROGRESS.md`: stage state, decisions, what the next session must know.
- [ ] Do NOT start Stage 3.
