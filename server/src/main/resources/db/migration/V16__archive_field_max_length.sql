-- V16 档案字段单条长度上限（0.4.0）：档案七字段（appearance/personality/background/abilities/
-- habits/relations/current_status）单条最大字符数。
-- 反硬编码纪律：此前上限是 Java 常量（MuseMaterialAdmin.ARCHIVE_FIELD_MAX 与
-- MuseGenerationService.ARCHIVE_FIELD_MAX 各存一份 500），改库无法生效、且两处可能漂移。
-- 现改为 muse_setting 单一事实源：服务端读库校验，bootstrap 全量下发设置键，
-- 客户端（桌面端词条表单）按同键设置输入框上限 ⇒ 改库即时生效、三端口径一致。
-- 本文件在 H2 MODE=MySQL 与 MySQL 8.4 下均可执行。

INSERT INTO muse_setting (setting_key, setting_value, value_type, min_value, max_value, description) VALUES
('material.archive.field.max.length', '500', 'int', 1, 5000, '词条档案单字段最大字符数（档案七项共用）');
