# Stage 14 (parallel track T): Training on Kaggle

> Session brief. Read first: `AGENTS.md`, `docs/PROGRESS.md`, then spec Sections 10 in `docs/spec/JARVIS_CORE_SPEC.md`.
> Implement ONLY this stage. Test-first. Stop when the acceptance tests below pass.

**Goal:** produce the adapters in Section 10.2 as early as the schemas stabilise (after Stage 5's tool schema and Stage 2's reader format are frozen).

**Deliverables:** `training/` as specified in Section 10.2: dataset generators with schema validators and hold-outs; the Kaggle notebook (checkpoint/resume, saves to the Kaggle output dir and optionally the Hugging Face Hub); evaluation scripts mapped to the gates; export scripts; a `manifest.json` writer; a `docs/training-runbook.md` for the owner (how to start a run, what to download, how to install an adapter on the phone).
**Interface contract with the runtime:** tool schema JSON, reader prompt template, and extractor schema are **generated from the Rust definitions** (a `jarvis schema export` command) so training and runtime cannot drift.

**Acceptance:** dry-run of the pipeline on a tiny model/dataset on the laptop CPU; eval gates computed on a held-out set; exported GGUF LoRA loads in `llama-server` on the laptop and passes the router regression test through the real Stage 5 pipeline.

**Device checks:** token rate and RAM with the adapter loaded vs merged; router accuracy re-measured with the on-device quantisation; thermal behaviour during a router+reader round.

---

## Session checklist (do not skip)
- [ ] Re-read the safety invariants in `AGENTS.md`.
- [ ] Write the acceptance tests listed above (they must fail before the code exists, where practical).
- [ ] Implement until `scripts/check.sh` is green.
- [ ] Add every item under "Deferred device checks" to `docs/device-checklist.md`.
- [ ] Record measured numbers (if any) in `docs/metrics.md`.
- [ ] Put ambiguities in `docs/QUESTIONS.md` with the safe default you chose.
- [ ] Update `docs/PROGRESS.md`: stage state, decisions, what the next session must know.
- [ ] Do NOT start Stage 15.
