-- 独立 hermitix-muse 服务：创作素材缓存与按用户隔离的组合抽卡历史。
CREATE TABLE muse_material (
    id          VARCHAR(36)   NOT NULL,
    category    VARCHAR(40)   NOT NULL,
    name        VARCHAR(255)  NOT NULL,
    summary     TEXT          NOT NULL,
    source      VARCHAR(40)   NOT NULL,
    source_url  VARCHAR(1000) NULL,
    tags        VARCHAR(500)  NULL,
    created_at  TIMESTAMP     NOT NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_muse_material_name ON muse_material (category, name, source);
CREATE INDEX idx_muse_material_category ON muse_material (category, created_at);

CREATE TABLE muse_draw (
    id              VARCHAR(36)  NOT NULL,
    user_id         VARCHAR(64)  NOT NULL,
    categories_json VARCHAR(500) NOT NULL,
    groups_json     MEDIUMTEXT   NOT NULL,
    format          VARCHAR(16)  NOT NULL,
    content         MEDIUMTEXT   NOT NULL,
    seed            BIGINT       NOT NULL,
    created_at      TIMESTAMP    NOT NULL,
    PRIMARY KEY (id)
);
CREATE INDEX idx_muse_draw_user ON muse_draw (user_id, created_at);
