-- V12 词条状态（停用 / 启用）+ 词条管理分页配置
-- 词条管理模块的状态筛选载体：status = 'ENABLED' | 'DISABLED'。
-- 停用语义 = 不参与抽卡池（装载过滤），内容编辑/删除权限不变（内置与联网词条仍只读）；
-- status 切换走 POST /api/muse/materials/{id}?action=enable|disable，对所有来源词条开放（管理操作非内容修改）。
-- DDL DEFAULT 为库级配置（已登记于数据库迁移序列定稿 §5.1）：新建词条默认启用，存量行不回填。
-- 分页键：词条管理 GET /materials 的默认每页条数与上限；缺省由服务端显式失败（不落代码常量）。

ALTER TABLE muse_material ADD COLUMN status VARCHAR(16) NOT NULL DEFAULT 'ENABLED';

CREATE INDEX idx_muse_material_status ON muse_material (status);

INSERT INTO muse_setting (setting_key, setting_value, value_type, min_value, max_value, description) VALUES
('materials.page.size.default', '20', 'int', 1, 200, '词条管理默认每页条数'),
('materials.page.size.max', '200', 'int', 1, 2000, '词条管理每页条数上限');