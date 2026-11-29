# G2 素材数据卡

## 内置素材

- 来源：本项目编写的创作素材，位于 `server/src/main/resources/muse-seeds.txt`。
- 版本：0.1.0，12 个分类，每类 12 条，合计 144 条。
- 用途：离线灵感参考，不作为历史、科学或法律事实的权威来源。
- 检查：分类标题、字段数、名称非空、摘要非空；每类数量在验收时单独核对。

## Wikimedia 素材

- 首选 `api.wikimedia.org` 的中文 Wikipedia Core REST 搜索，回退 `zh.wikipedia.org` MediaWiki API。
- 仅保存标题、摘要、分类、来源 URL、标签和采集时间，不保存用户正文。
- 过滤空摘要、消歧义页、非法来源 URL，限制字段长度并去除 HTML。
- 缓存于 `muse_material`，名称去重；删除本地 H2 数据库文件即可删除全部本地缓存和历史，操作前应先备份。
- 许可随原页面而定，使用时保留来源并遵守对应许可。
