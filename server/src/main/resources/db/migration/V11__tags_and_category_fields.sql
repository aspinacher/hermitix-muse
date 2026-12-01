-- 标签与档案字段数据化（V11）：标签从「逗号串文本」升级为结构化数据行（muse_tag + muse_material_tag），
-- 分类档案展示标题从桌面端硬编码迁入 muse_category_field（新增分类只加行，三端零发版可见）。
-- 约定：
-- * 标签名全局唯一（跨所有者），标签是结构定义（与分类同级），不做用户隔离；
-- * 合并 = 旧标签 status=MERGED 且 merged_into 指向存活标签，读时归一（关联不物理迁移，默认口径）；
-- * 迁移灌入的种子标签 id 与名称同值（确定性、双方言可生成），应用层新建标签 id = UUID，改名后 id 不变；
-- * 档案字段定义含 12 分类 + fiction-default/real-default 两个回退哨行（未知分类按 contentKind 回退），
--   field_key 与 muse_material 档案列一一对应，current_status 一并入库；
-- * 拆分灌入用递归 CTE 拆逗号串（H2 MODE=MySQL 与 MySQL 8 通用），DISTINCT 防 PK 冲突；
--   入库标签已过应用层校验（无逗号/换行/超长），理论上无拆分失败项。
-- 本文件在 H2 MODE=MySQL 与 MySQL 下均可执行；DDL DEFAULT 3 处已在《数据库迁移序列定稿》§5.1 登记。

CREATE TABLE muse_tag (
    id          VARCHAR(64)  NOT NULL,
    name        VARCHAR(64)  NOT NULL,
    status      VARCHAR(20)  NOT NULL DEFAULT 'ACTIVE',
    merged_into VARCHAR(64)  NULL,
    created_at  TIMESTAMP    NOT NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_muse_tag_name ON muse_tag (name);
CREATE INDEX idx_muse_tag_status ON muse_tag (status);

CREATE TABLE muse_material_tag (
    material_id VARCHAR(36)  NOT NULL,
    tag_id      VARCHAR(64)  NOT NULL,
    PRIMARY KEY (material_id, tag_id)
);
CREATE INDEX idx_muse_material_tag_tag ON muse_material_tag (tag_id);

CREATE TABLE muse_category_field (
    category_id VARCHAR(40)  NOT NULL,
    field_key   VARCHAR(40)  NOT NULL,
    label       VARCHAR(80)  NOT NULL,
    field_type  VARCHAR(20)  NOT NULL DEFAULT 'text',
    sort_order  INT          NOT NULL,
    required    BOOLEAN      NOT NULL DEFAULT FALSE,
    PRIMARY KEY (category_id, field_key)
);

-- 拆分灌入 1/2：把存量素材 tags 逗号串拆成唯一标签并注册（id=name 种子行）。
-- 锚成员 head/rest 必须由 tags 列表达式直接派生（拆第一段），不得用裸 NULL：
-- ① MySQL 8 递归 CTE 列类型由锚成员推导，裸 NULL 推导为空类型，递归分支赋值即报 Data too long
--   （H2 推导宽松不报错）；② 裸 NULL/CAST 的 CTE 列 collation 取连接默认（utf8mb4_0900_ai_ci），
--   与表列 collation（随库 utf8mb4_unicode_ci）比较时报 Illegal mix of collations；
--   表达式派生继承 tags 列的类型与 collation，双方言通用且无 schema 硬编码。
INSERT INTO muse_tag (id, name, status, created_at)
WITH RECURSIVE split (material_id, head, rest) AS (
    SELECT id,
           CASE WHEN LOCATE(',', tags) > 0 THEN TRIM(SUBSTRING(tags, 1, LOCATE(',', tags) - 1)) ELSE TRIM(tags) END,
           CASE WHEN LOCATE(',', tags) > 0 THEN SUBSTRING(tags, LOCATE(',', tags) + 1) ELSE NULL END
    FROM muse_material WHERE tags IS NOT NULL AND tags <> ''
    UNION ALL
    SELECT material_id,
           CASE WHEN LOCATE(',', rest) > 0 THEN TRIM(SUBSTRING(rest, 1, LOCATE(',', rest) - 1)) ELSE TRIM(rest) END,
           CASE WHEN LOCATE(',', rest) > 0 THEN SUBSTRING(rest, LOCATE(',', rest) + 1) ELSE NULL END
    FROM split WHERE rest IS NOT NULL AND rest <> ''
)
SELECT DISTINCT head, head, 'ACTIVE', CURRENT_TIMESTAMP FROM split
WHERE head IS NOT NULL AND head <> '';

-- 拆分灌入 2/2：按标签名回连，建立词条 × 标签关联（DISTINCT 防同素材同标签重复键）。
INSERT INTO muse_material_tag (material_id, tag_id)
WITH RECURSIVE split (material_id, head, rest) AS (
    SELECT id,
           CASE WHEN LOCATE(',', tags) > 0 THEN TRIM(SUBSTRING(tags, 1, LOCATE(',', tags) - 1)) ELSE TRIM(tags) END,
           CASE WHEN LOCATE(',', tags) > 0 THEN SUBSTRING(tags, LOCATE(',', tags) + 1) ELSE NULL END
    FROM muse_material WHERE tags IS NOT NULL AND tags <> ''
    UNION ALL
    SELECT material_id,
           CASE WHEN LOCATE(',', rest) > 0 THEN TRIM(SUBSTRING(rest, 1, LOCATE(',', rest) - 1)) ELSE TRIM(rest) END,
           CASE WHEN LOCATE(',', rest) > 0 THEN SUBSTRING(rest, LOCATE(',', rest) + 1) ELSE NULL END
    FROM split WHERE rest IS NOT NULL AND rest <> ''
)
SELECT DISTINCT s.material_id, t.id FROM split s
JOIN muse_tag t ON t.name = s.head
WHERE s.head IS NOT NULL AND s.head <> '';

-- 分类档案字段定义：12 分类 × 7 字段（六档案 + 当前状态），label 源自桌面端 ui.rs 现状提取（数据迁移非代码常量）。
INSERT INTO muse_category_field (category_id, field_key, label, field_type, sort_order, required) VALUES
('character', 'appearance', '外貌', 'text', 1, FALSE),
('character', 'personality', '性格', 'text', 2, FALSE),
('character', 'background', '背景经历', 'text', 3, FALSE),
('character', 'abilities', '能力技能', 'text', 4, FALSE),
('character', 'habits', '习惯偏好', 'text', 5, FALSE),
('character', 'relations', '人际关系', 'text', 6, FALSE),
('character', 'current_status', '当前状态', 'text', 7, FALSE);
INSERT INTO muse_category_field (category_id, field_key, label, field_type, sort_order, required) VALUES
('weapon', 'appearance', '形制外观', 'text', 1, FALSE),
('weapon', 'personality', '属性倾向', 'text', 2, FALSE),
('weapon', 'background', '铸造来历', 'text', 3, FALSE),
('weapon', 'abilities', '实战威能', 'text', 4, FALSE),
('weapon', 'habits', '养护讲究', 'text', 5, FALSE),
('weapon', 'relations', '传承脉络', 'text', 6, FALSE),
('weapon', 'current_status', '当前状态', 'text', 7, FALSE);
INSERT INTO muse_category_field (category_id, field_key, label, field_type, sort_order, required) VALUES
('prop', 'appearance', '外观形制', 'text', 1, FALSE),
('prop', 'personality', '灵力秉性', 'text', 2, FALSE),
('prop', 'background', '来历流转', 'text', 3, FALSE),
('prop', 'abilities', '异能效用', 'text', 4, FALSE),
('prop', 'habits', '启用讲究', 'text', 5, FALSE),
('prop', 'relations', '与主因缘', 'text', 6, FALSE),
('prop', 'current_status', '当前状态', 'text', 7, FALSE);
INSERT INTO muse_category_field (category_id, field_key, label, field_type, sort_order, required) VALUES
('clothing', 'appearance', '款式外观', 'text', 1, FALSE),
('clothing', 'personality', '气质风度', 'text', 2, FALSE),
('clothing', 'background', '裁制来历', 'text', 3, FALSE),
('clothing', 'abilities', '功用机能', 'text', 4, FALSE),
('clothing', 'habits', '洗护讲究', 'text', 5, FALSE),
('clothing', 'relations', '穿着场合', 'text', 6, FALSE),
('clothing', 'current_status', '当前状态', 'text', 7, FALSE);
INSERT INTO muse_category_field (category_id, field_key, label, field_type, sort_order, required) VALUES
('world', 'appearance', '地貌景观', 'text', 1, FALSE),
('world', 'personality', '天地脾性', 'text', 2, FALSE),
('world', 'background', '沿革变迁', 'text', 3, FALSE),
('world', 'abilities', '法则奇观', 'text', 4, FALSE),
('world', 'habits', '节律物候', 'text', 5, FALSE),
('world', 'relations', '势力格局', 'text', 6, FALSE),
('world', 'current_status', '当前状态', 'text', 7, FALSE);
INSERT INTO muse_category_field (category_id, field_key, label, field_type, sort_order, required) VALUES
('faction', 'appearance', '旗印装束', 'text', 1, FALSE),
('faction', 'personality', '行事风格', 'text', 2, FALSE),
('faction', 'background', '创立沿革', 'text', 3, FALSE),
('faction', 'abilities', '势力权能', 'text', 4, FALSE),
('faction', 'habits', '内部规矩', 'text', 5, FALSE),
('faction', 'relations', '外交盟约', 'text', 6, FALSE),
('faction', 'current_status', '当前状态', 'text', 7, FALSE);
INSERT INTO muse_category_field (category_id, field_key, label, field_type, sort_order, required) VALUES
('event', 'appearance', '场面景象', 'text', 1, FALSE),
('event', 'personality', '氛围底色', 'text', 2, FALSE),
('event', 'background', '起因源流', 'text', 3, FALSE),
('event', 'abilities', '波及后果', 'text', 4, FALSE),
('event', 'habits', '固定节律', 'text', 5, FALSE),
('event', 'relations', '民间传说', 'text', 6, FALSE),
('event', 'current_status', '当前状态', 'text', 7, FALSE);
INSERT INTO muse_category_field (category_id, field_key, label, field_type, sort_order, required) VALUES
('historical-figure', 'appearance', '形貌', 'text', 1, FALSE),
('historical-figure', 'personality', '风范气度', 'text', 2, FALSE),
('historical-figure', 'background', '生平沿革', 'text', 3, FALSE),
('historical-figure', 'abilities', '功业看点', 'text', 4, FALSE),
('historical-figure', 'habits', '遗风时评', 'text', 5, FALSE),
('historical-figure', 'relations', '人际关联', 'text', 6, FALSE),
('historical-figure', 'current_status', '当前状态', 'text', 7, FALSE);
INSERT INTO muse_category_field (category_id, field_key, label, field_type, sort_order, required) VALUES
('plant', 'appearance', '形态样貌', 'text', 1, FALSE),
('plant', 'personality', '生长习性', 'text', 2, FALSE),
('plant', 'background', '培育沿革', 'text', 3, FALSE),
('plant', 'abilities', '效用价值', 'text', 4, FALSE),
('plant', 'habits', '栽培养护', 'text', 5, FALSE),
('plant', 'relations', '人文关联', 'text', 6, FALSE),
('plant', 'current_status', '当前状态', 'text', 7, FALSE);
INSERT INTO muse_category_field (category_id, field_key, label, field_type, sort_order, required) VALUES
('animal', 'appearance', '形态样貌', 'text', 1, FALSE),
('animal', 'personality', '脾性气质', 'text', 2, FALSE),
('animal', 'background', '物种沿革', 'text', 3, FALSE),
('animal', 'abilities', '能力用途', 'text', 4, FALSE),
('animal', 'habits', '驯养习性', 'text', 5, FALSE),
('animal', 'relations', '文化关联', 'text', 6, FALSE),
('animal', 'current_status', '当前状态', 'text', 7, FALSE);
INSERT INTO muse_category_field (category_id, field_key, label, field_type, sort_order, required) VALUES
('attraction', 'appearance', '形貌格局', 'text', 1, FALSE),
('attraction', 'personality', '气质风貌', 'text', 2, FALSE),
('attraction', 'background', '历史沿革', 'text', 3, FALSE),
('attraction', 'abilities', '游览看点', 'text', 4, FALSE),
('attraction', 'habits', '时节天候', 'text', 5, FALSE),
('attraction', 'relations', '文化关联', 'text', 6, FALSE),
('attraction', 'current_status', '当前状态', 'text', 7, FALSE);
INSERT INTO muse_category_field (category_id, field_key, label, field_type, sort_order, required) VALUES
('landmark', 'appearance', '形态构造', 'text', 1, FALSE),
('landmark', 'personality', '环境气质', 'text', 2, FALSE),
('landmark', 'background', '建造沿革', 'text', 3, FALSE),
('landmark', 'abilities', '功能用途', 'text', 4, FALSE),
('landmark', 'habits', '维护节律', 'text', 5, FALSE),
('landmark', 'relations', '人文关联', 'text', 6, FALSE),
('landmark', 'current_status', '当前状态', 'text', 7, FALSE);

-- 回退哨行：未知分类（数据库新增、桌面端未升级）按 contentKind 回退到通用标题组。
INSERT INTO muse_category_field (category_id, field_key, label, field_type, sort_order, required) VALUES
('fiction-default', 'appearance', '外貌', 'text', 1, FALSE),
('fiction-default', 'personality', '性格', 'text', 2, FALSE),
('fiction-default', 'background', '背景经历', 'text', 3, FALSE),
('fiction-default', 'abilities', '能力技能', 'text', 4, FALSE),
('fiction-default', 'habits', '习惯偏好', 'text', 5, FALSE),
('fiction-default', 'relations', '人际关系', 'text', 6, FALSE),
('fiction-default', 'current_status', '当前状态', 'text', 7, FALSE);
INSERT INTO muse_category_field (category_id, field_key, label, field_type, sort_order, required) VALUES
('real-default', 'appearance', '形态样貌', 'text', 1, FALSE),
('real-default', 'personality', '气质特征', 'text', 2, FALSE),
('real-default', 'background', '历史沿革', 'text', 3, FALSE),
('real-default', 'abilities', '用途看点', 'text', 4, FALSE),
('real-default', 'habits', '时节习性', 'text', 5, FALSE),
('real-default', 'relations', '文化关联', 'text', 6, FALSE),
('real-default', 'current_status', '当前状态', 'text', 7, FALSE);

-- 新增设置键（标签筛选与管理上限）；标签名长度/每素材标签数复用既有 material.tag.max.length / material.tags.max.count。
INSERT INTO muse_setting (setting_key, setting_value, value_type, min_value, max_value, description) VALUES
('draw.tags.max.count', '8', 'int', 0, 100, '抽卡请求标签筛选数上限（0 = 禁用标签筛选）'),
('tag.list.limit.max', '200', 'int', 1, 2000, '单次列出标签的最大条数');
