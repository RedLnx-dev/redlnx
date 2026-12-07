-- classification: derived-costly (the AI-denoised camera-linear plane, ~2 s of
-- GPU per photo, stored beside the photo as collateral). This is the census of
-- those files, not their authority: the plane carries its own identity in its
-- header and the render matches on that, so a lost row costs one recomputation
-- and never a wrong picture.
CREATE TABLE ai_denoise_plane (
    asset_id   uuid PRIMARY KEY REFERENCES asset (id) ON DELETE CASCADE,
    -- blake3 of (model digest, camera matrix, tiling, the network's input
    -- buffer): what the file on disk must answer to before it is reused.
    plane_key  text NOT NULL,
    path       text NOT NULL,
    width      integer NOT NULL,
    height     integer NOT NULL,
    bytes      bigint NOT NULL,
    written_at timestamptz NOT NULL DEFAULT now()
);
