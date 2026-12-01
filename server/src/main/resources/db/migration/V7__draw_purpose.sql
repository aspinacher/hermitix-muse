-- 抽卡目的自定义配置：目的定义 + 目的词条组合 + 抽卡历史的目的快照。
-- 目的按 owner_user_id 隔离；词条组合以 muse_purpose_term 为唯一事实源（顺序即消费顺序）。
-- 校验规则（至少一词条、去重、可访问）在服务端落地；阈值从 muse_setting 读取，不在代码硬编码。
-- legacy 通道（categories 直传）保持零退化：新增列全部可空。
-- 本文件在 H2 MODE=MySQL 与 MySQL 下均可执行。

CREATE TABLE muse_purpose (
    id             VARCHAR(36)  NOT NULL,
    owner_user_id  VARCHAR(64)  NOT NULL,
    name           VARCHAR(80)  NOT NULL,
    description    VARCHAR(500) NULL,
    enabled        BOOLEAN      NOT NULL DEFAULT TRUE,
    created_at     TIMESTAMP    NOT NULL,
    updated_at     TIMESTAMP    NOT NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_muse_purpose_owner_name ON muse_purpose (owner_user_id, name);

CREATE TABLE muse_purpose_term (
    purpose_id  VARCHAR(36)  NOT NULL,
    material_id VARCHAR(64)  NOT NULL,
    sort_order  INT          NOT NULL DEFAULT 0,
    PRIMARY KEY (purpose_id, material_id)
);
CREATE INDEX idx_muse_purpose_term_order ON muse_purpose_term (purpose_id, sort_order);

ALTER TABLE muse_draw ADD COLUMN purpose_id VARCHAR(36) NULL;
ALTER TABLE muse_draw ADD COLUMN purpose_snapshot_json VARCHAR(4000) NULL;
CREATE INDEX idx_muse_draw_purpose ON muse_draw (purpose_id);

INSERT INTO muse_setting (setting_key, setting_value, value_type, min_value, max_value, description) VALUES
('purpose.name.max.length', '80', 'int', 1, 200, '抽卡目的名称最大字符数'),
('purpose.description.max.length', '500', 'int', 1, 2000, '抽卡目的说明最大字符数'),
('purpose.terms.max', '200', 'int', 1, 1000, '单个抽卡目的允许关联的最大词条数'),
('purpose.list.limit.max', '100', 'int', 1, 500, '单次列出抽卡目的的最大条数');
