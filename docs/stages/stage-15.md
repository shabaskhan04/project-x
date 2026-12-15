# Stage 15: Ingestion pipeline (implemented now, run later)

> Session brief. Read first: `AGENTS.md`, `docs/PROGRESS.md`, then spec Sections 7, 8 in `docs/spec/JARVIS_CORE_SPEC.md`.
> Implement ONLY this stage. Test-first. Stop when the acceptance tests below pass.

**Goal:** a proper pipeline for the owner's "later job".

**Deliverables:** `jarvis ingest` (runs on the **laptop**, not the phone) with pluggable **source adapters** (plain text/Markdown, JSON chat exports for Telegram/WhatsApp-style formats, email mbox, calendar ICS, PDF/Docx via laptop libraries, image OCR via laptop OCR) → **normaliser** (UTF-8, whitespace, message threading) → **deduper** (content hash, near-duplicate shingles) → **chunker** (conversation windows by time gap and speaker turns; documents by headings and sentence windows with overlap; **never splits a detected code/secret token**) → **temporal resolver** (turn "yesterday/next Friday" into absolute dates using the item's own timestamp) → **entity tagger** (people, places; rules + `extractor` adapter) → **fact extractor** (typed facts with provenance) → **secret detector** (finds likely passwords/codes/keys; **quarantines them for owner review** into a vault-import list instead of leaving them in chunks) → **bulk embedder** (laptop or Kaggle, same embedder and settings as the phone) → writes a portable **`.jbundle`** (SQLite file + manifest + hashes). `jarvis import file.jbundle` on the phone merges it idempotently (hash-based) and emits oplog entries for sync.

**Details:** resumable, rate-limited, progress reporting; dry-run mode with a report of what would be imported; per-source privacy rules (skip lists); a review UI/CLI for quarantined secrets and low-confidence facts.

**Acceptance:** fixtures for each adapter; idempotent re-import; no secret remains in `chunks` after the secret-detector fixture run; temporal-resolution tests; a 50k-chunk import completes within the laptop resource limits; bundle import on the 900 MB harness succeeds.

**Device checks:** import time and RAM for a 10k-chunk bundle; search quality on the owner's real data using the own-data eval set.

---

## Session checklist (do not skip)
- [ ] Re-read the safety invariants in `AGENTS.md`.
- [ ] Write the acceptance tests listed above (they must fail before the code exists, where practical).
- [ ] Implement until `scripts/check.sh` is green.
- [ ] Add every item under "Deferred device checks" to `docs/device-checklist.md`.
- [ ] Record measured numbers (if any) in `docs/metrics.md`.
- [ ] Put ambiguities in `docs/QUESTIONS.md` with the safe default you chose.
- [ ] Update `docs/PROGRESS.md`: stage state, decisions, what the next session must know.
- [ ] Do NOT start Stage 16.
