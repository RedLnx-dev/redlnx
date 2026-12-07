ALTER TABLE asset_lineage DROP CONSTRAINT asset_lineage_role_check;
ALTER TABLE asset_lineage ADD CONSTRAINT asset_lineage_role_check
    CHECK (role IN ('hdr', 'panorama'));
