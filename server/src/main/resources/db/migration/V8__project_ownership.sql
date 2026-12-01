-- Project 归属层：项目 1:N 抽卡目的（强归属），目的只能属于一个项目。
-- V7 已存在的目的按 owner 归入自动创建的项目行（数据迁移，非代码默认值）；
-- 项目状态 ACTIVE/ARCHIVED 由服务端按读库值校验，归档项目的目的冻结（不可改、不可抽）。
-- 权限语义：项目与目的按 owner_user_id 隔离，越权一律按「不存在」处理（反枚举）。
-- 本文件在 H2 MODE=MySQL 与 MySQL 下均可执行。

CREATE TABLE muse_project (
    id             VARCHAR(36)  NOT NULL,
    owner_user_id  VARCHAR(64)  NOT NULL,
    name           VARCHAR(80)  NOT NULL,
    description    VARCHAR(500) NULL,
    status         VARCHAR(20)  NOT NULL DEFAULT 'ACTIVE',
    created_at     TIMESTAMP    NOT NULL,
    updated_at     TIMESTAMP    NOT NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_muse_project_owner_name ON muse_project (owner_user_id, name);
CREATE INDEX idx_muse_project_owner ON muse_project (owner_user_id, status);

ALTER TABLE muse_purpose ADD COLUMN project_id VARCHAR(36) NULL;
CREATE INDEX idx_muse_purpose_project ON muse_purpose (project_id);

-- V7 存量目的归属：按 owner 各建一个项目行，名称取自用户数据的归属标识（不引入代码字典项）。
INSERT INTO muse_project (id, owner_user_id, name, description, status, created_at, updated_at)
SELECT CONCAT('v7-migrate-', owner_user_id), owner_user_id,
       CONCAT('原目的（', owner_user_id, '）'), 'V7 存量抽卡目的的归属项目', 'ACTIVE',
       TIMESTAMP '2026-01-01 00:00:00', TIMESTAMP '2026-01-01 00:00:00'
FROM (SELECT DISTINCT owner_user_id FROM muse_purpose) existing;
UPDATE muse_purpose SET project_id = CONCAT('v7-migrate-', owner_user_id) WHERE project_id IS NULL;

-- 唯一语义从 (owner,name) 迁移到 (project_id,name)：项目内唯一。
-- 列保持 nullable 以兼容双库 ALTER 语法差异，非空与归属一致性由服务端校验链强制（应用层校验优先）。
ALTER TABLE muse_purpose DROP INDEX uk_muse_purpose_owner_name;
CREATE UNIQUE INDEX uk_muse_purpose_project_name ON muse_purpose (project_id, name);

INSERT INTO muse_setting (setting_key, setting_value, value_type, min_value, max_value, description) VALUES
('project.name.max.length', '80', 'int', 1, 200, '项目名称最大字符数'),
('project.description.max.length', '500', 'int', 1, 2000, '项目说明最大字符数'),
('project.list.limit.max', '100', 'int', 1, 500, '单次列出项目的最大条数');
