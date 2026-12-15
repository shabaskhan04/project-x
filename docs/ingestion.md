# Stage 15 memory import

Build the storage CLI with `cargo build --release -p jarvis-storage --bin jarvis`.
Use a private working directory on an encrypted laptop disk. The laptop CLI
uses Python 3.11+, Poppler's pdftotext for PDF and Tesseract for OCR. Install
Pillow 10.1+ for the fixture suite. Android builds omit the Python launcher.

Start a trusted local llama.cpp embedding endpoint with the phone embedding
model and pooling configuration. Match its model identifier exactly. Never
point the port at a proxy. Use synthetic data with `--fake` for testing.
The example assumes the built executable is on PATH.

```sh
jarvis ingest memories.jbundle --dry-run --skip excluded.txt notes.md mail.mbox excluded.txt
jarvis ingest memories.jbundle --model "$EMBED_MODEL" --port 8081 notes.md mail.mbox
jarvis ingest memories.jbundle --review
jarvis ingest memories.jbundle --review --accept 1
jarvis ingest memories.jbundle --review --reject 2
```

Review the original source privately before deciding on an ID. The listing
shows the type, source SHA-256 (compare with sha256sum), one-based record
position and state. Values stay masked. A record is a paragraph or heading
section, message, email or event. The **.jbundle.private** SQLite file holds
plaintext quarantined records, candidate facts and cached vectors. Keep it
on the laptop with mode 0600. Approved secret records form the vault_import
view for manual processing. Rule candidates for city, employer, name and
birthday retain provenance and review state here. No candidate automatically
updates facts or the vault. Prior candidates and cached embeddings persist
even if a later run skips that source. Remove the private file securely when
finished and use a fresh output name for a new collection.

Detection is heuristic. It can miss unlabeled secrets or quarantine harmless
numbers. Exclude sensitive files before running. Exact resolved paths supplied
with repeated `--skip` are omitted before reading. Dry runs print counts
without writing databases or embedding. Real runs checkpoint vectors in
batches of 128 and pace local HTTP requests at up to 20 per second. Repeat
the same command to reuse completed vectors. Each successful run replaces
the output with the current input set. Failed runs leave the previous output
in place. Inspect counts before transferring anything.

## Inputs and limits

- Supply individual files up to 64 MiB each. The worker limits virtual
  memory to 1.5 GiB and individual output files to 2 GiB.
- UTF-8 text and Markdown, text PDF, DOCX paragraphs, PNG/JPEG/TIFF OCR.
  Document windows prefer sentence boundaries and overlap by up to 16 words.
- JSON message arrays or a messages object with text/body/message,
  from/sender/author, ISO date or epoch seconds/milliseconds. Telegram
  rich-text arrays are flattened. Use chat_id or thread_id for multiple
  threads. Plain MIME mbox mail groups by subject. Windows break after
  eight turns, a gap over 30 minutes, unknown or reversed times, or size.
- ICS VEVENT uses DTSTART, SUMMARY, DESCRIPTION and LOCATION. Recurrences
  are not expanded. Naive dates use UTC. Yesterday and next weekday use
  the item's calendar date before UTC conversion. Undated text is unchanged.
- Deduplication keeps the first identical chunk. For 30+ words a sample
  of five-word shingles finds candidates for a 90% Jaccard comparison.
  Person and place tags use speakers and simple English rules. The optional
  extractor callback accepts only literal spans. No generative model runs.

## Transfer and import

Transfer **only the .jbundle** over an authenticated private channel. It
contains readable memory. Version 1 SQLite stores items with JSON metadata,
int8 embedding and SHA-256 of UTF-8 payload followed by vector bytes.
The manifest stores version, model, count, completion flag and SHA-256 of
the model followed by ordered ASCII row hashes. This detects damage.
Anyone able to rewrite the bundle can recompute these hashes.

Run `jarvis import memories.jbundle` in the phone's private database directory.
Import checks local vault collisions and merges in one transaction. Existing
chunk hashes retain their original metadata and vectors. New chunks trigger
search indexing and sync logging. Retry an interrupted import from the start.
Allow disk space for the database, indexes and WAL.

## Verification

```sh
cargo build --release -p jarvis-storage --bin jarvis
python3 -m unittest ingestion.test_ingest
bash ingestion/scale.sh
scripts/check.sh
```

The scale test needs Docker and the ci/limits.sh image. All fixtures are synthetic.
