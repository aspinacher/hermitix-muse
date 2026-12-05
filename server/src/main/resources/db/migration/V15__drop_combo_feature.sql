-- 组合功能物理下线（V15）：产品无组合功能（用户裁定 2026-12-05，见需求文档附录 B）
-- 由 V13 创建的组合表/列/索引/配置在此删除；标签维度（V13 的 muse_tag.dimension）保留。
-- 迁移路径：V13 建 → V15 删（新旧库一致，无 IF EXISTS 兼容问题）。
-- 本文件在 H2 MODE=MySQL 与 MySQL 下均可执行。

DROP TABLE muse_combo_slot;
DROP TABLE muse_combo;

DROP INDEX idx_muse_draw_combo;
ALTER TABLE muse_draw DROP COLUMN combo_snapshot_json;
ALTER TABLE muse_draw DROP COLUMN combo_id;

DELETE FROM muse_setting WHERE setting_key LIKE 'combo.%';
