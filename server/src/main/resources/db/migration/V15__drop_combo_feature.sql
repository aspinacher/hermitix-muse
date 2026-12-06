-- 组合功能物理下线（V15）：产品无组合功能（用户裁定 2026-12-05，见需求文档附录 B）
-- 由 V13 创建的组合表/列/索引/配置在此删除；标签维度（V13 的 muse_tag.dimension）保留。
-- 迁移路径：V13 建 → V15 删（新旧库一致，无 IF EXISTS 兼容问题）。
-- 本文件在 H2 MODE=MySQL 与真 MySQL 8.4 下均可执行（2026-12-07 冒烟：DROP INDEX 必须带 ON <表>——
-- MySQL 不接受裸形式，H2 的 MySQL 模式容忍它；带 ON 两者皆通）。

DROP TABLE muse_combo_slot;
DROP TABLE muse_combo;

DROP INDEX idx_muse_draw_combo ON muse_draw;
ALTER TABLE muse_draw DROP COLUMN combo_snapshot_json;
ALTER TABLE muse_draw DROP COLUMN combo_id;

DELETE FROM muse_setting WHERE setting_key LIKE 'combo.%';
