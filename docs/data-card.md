# G2 素材数据卡

## 内置素材（预埋批次）

- 来源：构建期由大模型生成、经格式与质量校验后写入 Flyway 迁移 `server/src/main/resources/db/migration/V4__llm_seed_materials.sql`（12 类 × 20 条；人物含真实姓名与六项档案，真实分类档案按语义映射）。
- 版本：0.3.0 预埋批次（V4 迁移），`seed_batch='v4-llm-20261130'`；运行时从数据库 `muse_material` 读取，运行时不再实时调用大模型。
- 缺失回退：虚构分类（character/weapon/prop/clothing/world/faction/event）池不足时由 `muse_vocab` 词库 + 本地模板生成补足（`source='generated'`，`seed_batch='vocab-fallback-20261130'`），同名幂等回读；真实分类不足返回可读错误（联网补全或扩充素材）。
- 用途：离线灵感参考，不作为历史、科学或法律事实的权威来源。
- 检查：`SeedQualityTest`（每类 20 条、批次号、摘要 ≥20 字、六档案齐全且每项 ≥10 字、人物 2～4 字真实姓名、类内名称唯一、唯一键不冲突、无占位符、fiction/real 属性正确）；`MuseGenerationServiceTest` 守护回退生成路径。

## Wikimedia 素材

- 首选 `api.wikimedia.org` 的中文 Wikipedia Core REST 搜索，回退 `zh.wikipedia.org` MediaWiki API。
- 仅保存标题、摘要、分类、来源 URL、标签和采集时间，不保存用户正文。
- 过滤空摘要、消歧义页、非法来源 URL，限制字段长度并去除 HTML。
- 缓存于 `muse_material`，名称去重；删除本地 H2 数据库文件即可删除全部本地缓存和历史，操作前应先备份。
- 许可随原页面而定，使用时保留来源并遵守对应许可。
