-- Models of different widths share `embedding` (SigLIP 2 L/16 is 1024-d,
-- EmbeddingGemma 2 768-d): the column takes any dimension, and each model gets
-- a partial HNSW index on its own `embedding::vector(dims)` rows, built at
-- population (`Store::ensure_hnsw_index`). Existing vectors are kept as they are.
DROP INDEX IF EXISTS embedding_hnsw_cosine_idx;
ALTER TABLE embedding ALTER COLUMN embedding TYPE vector;
