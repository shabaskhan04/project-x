-- Versioned embedding metadata. Each chunk vector records the provider,
-- model revision, quantization, normalization, content hash, indexing status
-- and privacy class so model changes never mix incompatible vectors.
ALTER TABLE chunks ADD COLUMN emb_provider TEXT;
ALTER TABLE chunks ADD COLUMN emb_revision TEXT;
ALTER TABLE chunks ADD COLUMN emb_quant TEXT;
ALTER TABLE chunks ADD COLUMN emb_norm TEXT;
ALTER TABLE chunks ADD COLUMN emb_hash TEXT;
ALTER TABLE chunks ADD COLUMN emb_index_status TEXT;
ALTER TABLE chunks ADD COLUMN emb_privacy TEXT;
CREATE INDEX IF NOT EXISTS chunks_emb_model ON chunks(emb_model, emb_index_status);
PRAGMA user_version=12;
