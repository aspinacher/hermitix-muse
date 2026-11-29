-- 0.2.0：自定义素材归属、历史收藏备注及可复现元数据。
ALTER TABLE muse_material ADD COLUMN owner_user_id VARCHAR(64) NOT NULL DEFAULT '';
ALTER TABLE muse_material ADD COLUMN updated_at TIMESTAMP NULL;
CREATE INDEX idx_muse_material_owner ON muse_material (owner_user_id, category, updated_at);

ALTER TABLE muse_draw ADD COLUMN favorite BOOLEAN NOT NULL DEFAULT FALSE;
ALTER TABLE muse_draw ADD COLUMN note VARCHAR(500) NULL;
ALTER TABLE muse_draw ADD COLUMN algorithm VARCHAR(40) NOT NULL DEFAULT 'java-random-v1';
ALTER TABLE muse_draw ADD COLUMN catalog_fingerprint VARCHAR(64) NOT NULL DEFAULT '';
CREATE INDEX idx_muse_draw_favorite ON muse_draw (user_id, favorite, created_at);
