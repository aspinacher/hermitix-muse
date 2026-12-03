-- 词条批量导入上限（V14 / 0.4.0）：单次 POST /api/muse/materials/import 允许的最大条目数。
-- 上限走 muse_setting（反硬编码纪律：阈值不得写死在代码），改库即时生效。
-- 本文件在 H2 MODE=MySQL 与 MySQL 下均可执行。

INSERT INTO muse_setting (setting_key, setting_value, value_type, min_value, max_value, description) VALUES
('material.import.batch.max', '500', 'int', 1, 10000, '单次批量导入允许的最大词条数');
