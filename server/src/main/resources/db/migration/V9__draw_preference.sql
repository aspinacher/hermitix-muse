-- 抽卡偏好体系（V9）：偏好作为数据行修饰抽卡池——白名单 / 排除 / 权重三种模式，
-- 抽卡时按「分类级 > 全局级、priority 降序、创建时间升序、id 字典序」全序裁决，
-- 权重叠乘后按 weight.min / cap 钳制；全部阈值来自 muse_setting，不在代码硬编码。
-- 权重倍率统一以「千分之一」整数存储（1000 = 1.0 倍），与既有 int-only 设置管线兼容；
-- 偏好按 owner_user_id 隔离，purpose_id = '*' 表示跨目的全局偏好，其余值应用层校验目的存在与归属。
-- 无偏好行时抽卡走原均匀算法逐字节一致（零退化）。本文件在 H2 MODE=MySQL 与 MySQL 下均可执行。

CREATE TABLE muse_preference (
    id             VARCHAR(36)   NOT NULL,
    owner_user_id  VARCHAR(64)   NOT NULL,
    purpose_id     VARCHAR(36)   NOT NULL,
    name           VARCHAR(80)   NOT NULL,
    scope          VARCHAR(20)   NOT NULL,
    category       VARCHAR(40)   NOT NULL DEFAULT '',
    mode           VARCHAR(20)   NOT NULL,
    selector_json  VARCHAR(2000) NOT NULL,
    params_json    VARCHAR(500)  NOT NULL,
    enabled        BOOLEAN       NOT NULL DEFAULT TRUE,
    priority       INT           NOT NULL DEFAULT 0,
    note           VARCHAR(200)  NULL,
    created_at     TIMESTAMP     NOT NULL,
    updated_at     TIMESTAMP     NOT NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_muse_pref_name ON muse_preference (owner_user_id, purpose_id, scope, category, name);
CREATE INDEX idx_muse_pref_owner ON muse_preference (owner_user_id, purpose_id, enabled);

ALTER TABLE muse_draw ADD COLUMN pref_snapshot_json VARCHAR(4000) NULL;

INSERT INTO muse_setting (setting_key, setting_value, value_type, min_value, max_value, description) VALUES
('preference.name.max.length', '80', 'int', 1, 200, '偏好名称最大字符数'),
('preference.note.max.length', '200', 'int', 1, 1000, '偏好备注最大字符数'),
('preference.selector.max.entries', '200', 'int', 1, 2000, '单条偏好显式词条数上限'),
('preference.max.per.purpose', '20', 'int', 1, 100, '单用户单目的（含全局 * 桶）允许的偏好数上限'),
('preference.list.limit.max', '100', 'int', 1, 500, '单次列出偏好的最大条数'),
('preference.weight.max', '10000', 'int', 1000, 100000, '权重倍率上限，单位千分之一（10000 = 10.0 倍）'),
('preference.weight.min', '100', 'int', 1, 1000, '权重倍率下限，单位千分之一（100 = 0.1 倍）'),
('preference.cap.max', '100000', 'int', 1000, 1000000, '叠乘后单词条权重钳制上限，单位千分之一（100000 = 100.0 倍）'),
('preference.fallback.warn', '1', 'int', 0, 1, '池不足降级是否写入 warning（1 = 写入）');
