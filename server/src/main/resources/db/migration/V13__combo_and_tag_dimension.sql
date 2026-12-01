-- 组合模板（V13 / 0.4.0，组合化重设计 P1）：muse_combo + muse_combo_slot + muse_tag.dimension
-- 组合 = 一次抽卡的「配方」：槽位序列（名称 / 候选来源 / 每槽张数 / 维度约束）。
-- owner_user_id 空串 = 全局共享（沿用 builtin 语义）；同 owner 组合名唯一（应用层 400 反枚举）。
-- 槽位候选来源（entry_ids / category_id / tag_filter）至少一种非空由服务端校验（D7），不在 SQL 层限制。
-- muse_tag.dimension 回填规则：档案维度标签（命名/外观/性格/背景/能力/习惯/关系/身份/表字/别号/本名）
--   dimension = 自身名；元维度「标签」（词条「X 标签·Y」承载主题值 Y）→ '主题'（首个交叉维度）。
--   规则数据化：不枚举清单，用 name 自回填 + 单特例，后续新维度均为纯数据行。
-- legacy 通道零退化：muse_draw 新增列全部可空、不回填。
-- 本文件在 H2 MODE=MySQL 与 MySQL 下均可执行。

CREATE TABLE muse_combo (
    id             VARCHAR(36)  NOT NULL,
    owner_user_id  VARCHAR(64)  NOT NULL DEFAULT '',
    name           VARCHAR(120) NOT NULL,
    description    VARCHAR(500) NULL,
    status         VARCHAR(16)  NOT NULL DEFAULT 'ENABLED',
    created_at     TIMESTAMP    NOT NULL,
    updated_at     TIMESTAMP    NOT NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_muse_combo_owner_name ON muse_combo (owner_user_id, name);

CREATE TABLE muse_combo_slot (
    combo_id        VARCHAR(36)   NOT NULL,
    slot_index      INT           NOT NULL,
    name            VARCHAR(60)   NOT NULL,
    category_id     VARCHAR(40)   NULL,
    tag_filter_json VARCHAR(1000) NULL,
    entry_ids_json  VARCHAR(2000) NULL,
    count           INT           NOT NULL DEFAULT 1,
    PRIMARY KEY (combo_id, slot_index)
);

ALTER TABLE muse_tag ADD COLUMN dimension VARCHAR(64) NOT NULL DEFAULT '';
UPDATE muse_tag SET dimension = name WHERE name <> '标签';
UPDATE muse_tag SET dimension = '主题' WHERE name = '标签';

ALTER TABLE muse_draw ADD COLUMN combo_id VARCHAR(36) NULL;
ALTER TABLE muse_draw ADD COLUMN combo_snapshot_json VARCHAR(6000) NULL;
CREATE INDEX idx_muse_draw_combo ON muse_draw (combo_id);

INSERT INTO muse_setting (setting_key, setting_value, value_type, min_value, max_value, description) VALUES
('combo.name.max.length', '120', 'int', 1, 500, '组合名称最大字符数'),
('combo.slots.max', '8', 'int', 1, 32, '单个组合允许的最大槽位数'),
('combo.slot.count.max', '8', 'int', 1, 32, '单个槽位允许的最大每槽张数'),
('combo.max.per.owner', '50', 'int', 1, 1000, '单 owner 允许创建的最大组合数'),
('combo.slot.name.max.length', '60', 'int', 1, 200, '槽位名称最大字符数');
