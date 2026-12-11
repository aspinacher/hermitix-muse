//! musectl 命令行定义（clap derive）。命令树与全局开关见 docs/数据资料/归档/三端使用方式设计.md §5.1。

use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

/// 帮助里的示例清单（**单一真源**）：每项 = (用途说明, 可直接复制的命令)。
///
/// 成熟 CLI 惯例（2026-12-09 联网调研）：Rust 社区共识是「在 `after_help` 里给几条示例命令，
/// 用户最爱直接复制粘贴」（users.rust-lang.org：What do people expect from a CLI in terms of
/// documentation）；clap 官方把 `after_help` 定位为「出现在选项之后的自由说明文本」，正是为此设计。
///
/// 两条自律：
///   1. 每个示例命令都**必须能被 clap 解析**——由 `examples_are_parseable` 测试逐条验证
///      （用 `try_parse_from`，只做参数校验、不触网）；
///   2. 示例覆盖全部主要命令族，避免「帮助里有的命令族一个示例都没有」。
pub const EXAMPLES: &[(&str, &str)] = &[
    ("检查服务端是否可达", "musectl health"),
    ("拉取分类与业务上限并刷新本地缓存", "musectl bootstrap"),
    ("列出素材分类", "musectl categories"),
    ("按分类抽 3 组（给定种子可复现）", "musectl draw -c character -r 3 --seed 42"),
    ("按抽卡目的抽卡（目的通道，种子可复现）", "musectl draw --purpose <目的ID> --seed 42"),
    ("按标签筛选抽卡（多标签交集）", "musectl draw -c character --tags 剑器 --seed 42"),
    ("查看抽卡历史", "musectl draws --limit 10"),
    ("只看收藏的抽卡记录", "musectl favorites list"),
    ("检索启用中的词条", "musectl materials list --status ENABLED"),
    ("列出创作工程（含已归档）", "musectl projects list"),
    ("只列出已归档工程（便于恢复）", "musectl projects list --archived"),
    ("破坏性操作先预览（不执行变更）", "musectl --dry-run materials delete <词条ID>"),
    ("离线写队列状态（离线可用）", "musectl --offline sync --status"),
    ("联网后推送离线期间的写入", "musectl sync"),
    ("机器可读输出（成功与失败均为 JSON）", "musectl --output json draw -c character --seed 42"),
];

/// 生成 `--help` 末尾的示例区块文本。
pub fn examples_help() -> String {
    let mut text = String::from("\n示例：\n");
    for (purpose, command) in EXAMPLES {
        text.push_str(&format!("  {command}\n      {purpose}\n"));
    }
    text.push_str("\n环境变量：MUSE_SERVER_URL / MUSE_TOKEN / MUSE_PROFILE / MUSE_OUTPUT / MUSE_CACHE_DIR\n");
    text.push_str("退出码：0 成功 · 2 用法/本地错误 · 3 连接失败 · 4 服务端业务拒绝 · 5 服务端内部错误\n");
    text
}

#[derive(Debug, Parser)]
#[command(
    name = "musectl",
    version,
    about = "Hermitix Muse 命令行入口：健康检查 / 元数据 / 抽卡 / 历史 / 素材 / 收藏 / profile 管理",
    disable_help_subcommand = true
)]
pub struct Cli {
    /// 服务地址（覆盖 profile 与 MUSE_SERVER_URL）
    #[arg(long, global = true, env = "MUSE_SERVER_URL")]
    pub server: Option<String>,
    /// Bearer 令牌（覆盖 profile 与 MUSE_TOKEN）
    #[arg(long, global = true, env = "MUSE_TOKEN")]
    pub token: Option<String>,
    /// 使用的 profile 名（覆盖 MUSE_PROFILE 与 default_profile）
    #[arg(long, global = true, env = "MUSE_PROFILE")]
    pub profile: Option<String>,
    /// 配置文件路径（默认 ~/.muse/config.toml；测试隔离用）
    #[arg(long, global = true, env = "MUSE_CONFIG_PATH")]
    pub config: Option<PathBuf>,
    /// 离线模式（S3 起）：仅 draw/categories/config 可用，读本地缓存不联网（设计 §4.2/§4.3；
    /// draw 必须显式 --seed，目的/偏好/标签通道需 `bootstrap --with-pools` 同拉的四类快照；
    /// --tags 标签筛选（S7，legacy 分类通道）同样需要五快照内的标签快照做名称 → ID 映射）
    #[arg(long, global = true)]
    pub offline: bool,
    /// 全局输出格式（机器可读契约）：human=人读默认；json=任何命令都输出可解析 JSON（stdout），
    /// 失败时 stderr 亦输出 JSON 错误对象（code/message/traceId/suggestion/exitCode）。
    ///
    /// 参数名用 `--output` 而非 `--format`：clap 的 global 参数与子命令同名会**共用同一个字段**
    /// （子命令写 --format 也会落到全局字段），导致「全局 vs 子命令」的优先级无法区分。
    /// 取名 `--output` 后两者各自独立：全局 `--output json` 覆盖子命令 `--format`（flag 覆盖惯例）。
    #[arg(long, global = true, env = "MUSE_OUTPUT", value_parser = ["human", "json"])]
    pub output: Option<String>,
    /// 预览模式：**只报告将发生的变更，不实际执行**（成熟 CLI 通行实践：cli-agent-spec 把
    /// `--dry-run`/`--apply` 两阶段列为近通用约定，破坏性命令尤甚）。
    /// 破坏性命令（删除词条/停用词条/归档工程/取消收藏）在预览下不发写请求，
    /// 只读取目标并输出「将要做什么 + 影响范围 + 危险等级」；JSON 输出带 `dryRun` 与 `danger` 字段。
    #[arg(long, global = true, env = "MUSE_DRY_RUN")]
    pub dry_run: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// 健康检查（GET /health）
    Health,
    /// 拉取分类与业务配置并刷新本地缓存
    Bootstrap(BootstrapArgs),
    /// 列出素材分类（读本地缓存，缺失时自动拉取；--offline 时仅读缓存）
    Categories,
    /// 抽卡（远程：--purpose 目的通道 / --tags 标签筛选 / -c 分类直传，
    /// 目的与标签互斥（服务端 400 镜像）；markdown/text 透传服务端渲染，json 输出完整信封）
    Draw(DrawArgs),
    /// 抽卡历史列表（GET /api/muse/draws）
    Draws(DrawsArgs),
    /// 素材管理（list/create/update/delete/enable/disable）
    Materials(MaterialsArgs),
    /// 收藏管理（list = 仅收藏历史；toggle = 收藏/取消）
    Favorites(FavoritesArgs),
    /// 抽卡历史备注写入（离线时入队，联网后 sync 推送）
    DrawNote(DrawNoteArgs),
    /// 创作工程管理（list/create/archive/restore）——需求 FUNC-01「新建、归档/恢复」的客户端入口
    Projects(ProjectsArgs),
    /// 同步离线写队列（把离线期间的收藏/备注写入推送到服务端）
    Sync(SyncArgs),
    /// profile 配置管理（~/.muse/config.toml）
    Config(ConfigArgs),
    /// 生成 shell 补全脚本（bash/zsh/fish/elvish——优秀 CLI 标配）
    Completions {
        /// 目标 shell
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
}

#[derive(Debug, Args)]
pub struct BootstrapArgs {
    /// 同时按分类分页拉取启用池快照入缓存（draw --offline 的前置；不传仅刷分类与设置）
    #[arg(long)]
    pub with_pools: bool,
}

#[derive(Debug, Args)]
pub struct DrawArgs {
    /// 素材分类 id（逗号分隔可多值）；缺省读 profile defaults.categories
    #[arg(short = 'c', long, value_delimiter = ',')]
    pub categories: Vec<String>,
    /// 抽卡目的 id（服务端 V7 起目的通道）：与 -c/--categories、--tags 互斥（服务端 400 镜像）；
    /// 目的的分类与候选池由目的词条组合推导；离线 = 从本地目的快照组装（bootstrap --with-pools 同拉）
    #[arg(long)]
    pub purpose: Option<String>,
    /// 组合轮数；缺省读 bootstrap 设置 draw.count.default，再无则报错；允许区间由设置 draw.count.min / draw.count.max 决定，超出会被夹取
    #[arg(short = 'r', long)]
    pub rounds: Option<u32>,
    /// 种子（给定即幂等，可网络层安全重试）
    #[arg(long, allow_hyphen_values = true)]
    pub seed: Option<i64>,
    /// 生效偏好 ID（逗号分隔可多值）；远程 = request.preferenceIds 显式收窄（缺省 = 该目的全部启用偏好）；
    /// 离线 = 从本地偏好缓存收窄（缓存缺失即显式失败）
    #[arg(long, value_delimiter = ',')]
    pub preference: Vec<String>,
    /// 标签筛选（V11，多标签 AND；仅 legacy 分类通道）：逗号分隔可多值，另支持中文逗号「，」
    /// 与顿号「、」分隔（与桌面端输入框同口径）；trim 去空、忽略大小写去重（服务端口径）；
    /// 与 --purpose 互斥（服务端 400 镜像）；上限取设置 draw.tags.max.count（0 = 禁用）；
    /// 离线 = 缓存的标签快照做名称 → ID 映射后按分类池过滤（bootstrap --with-pools 同拉）
    #[arg(long, value_delimiter = ',')]
    pub tags: Vec<String>,
    /// 输出格式：human（本地表格，默认）| markdown | json（完整信封）| text
    #[arg(long)]
    pub format: Option<String>,
    /// 另存文件；缺省打印 stdout
    #[arg(long)]
    pub out: Option<PathBuf>,
    /// 结果后附 catalogFingerprint / 种子 / 算法 / 复现命令（复现归因）
    #[arg(long)]
    pub explain: bool,
    /// 显式负反馈「换一批／不喜欢」：被排除的素材 id（逗号分隔可多值）；抽卡时从池中移除。缺省 = 不排除
    #[arg(long, value_delimiter = ',')]
    pub exclude: Vec<String>,
    /// 关闭「连接失败按种子幂等重试一次」（设计 §5.6 默认开启）
    #[arg(long)]
    pub no_retry: bool,
}

/// 抽卡历史列表参数（GET /api/muse/draws?limit&favoriteOnly）。
#[derive(Debug, Clone, Args)]
pub struct DrawsArgs {
    /// 返回条数上限（超出时服务端夹取到设置 history.query.limit.max 允许的区间；默认值以库中设置为准）
    #[arg(long)]
    pub limit: Option<u32>,
    /// 仅看收藏
    #[arg(long)]
    pub favorite_only: bool,
    /// 输出格式：human（表格，默认）| json（完整信封）
    #[arg(long)]
    pub format: Option<String>,
}

/// 抽卡历史备注写入参数（PATCH /api/muse/draws/{id}，设值语义 ⇒ 天然幂等）。
#[derive(Debug, Clone, Args)]
pub struct DrawNoteArgs {
    /// 抽卡历史 id
    pub id: String,
    /// 备注内容（留空表示清除备注）
    #[arg(long)]
    pub note: String,
    /// 输出格式：human（摘要，默认）| json（完整信封）
    #[arg(long)]
    pub format: Option<String>,
}

/// 素材管理子命令（CRUD + 停启用；服务端无单条 GET 路由，读路径统一走 list）。
#[derive(Debug, Clone, Args)]
pub struct MaterialsArgs {
    #[command(subcommand)]
    pub command: MaterialsCommand,
}

#[derive(Debug, Clone, Subcommand)]
pub enum MaterialsCommand {
    /// 分页列表（GET /api/muse/materials）
    List(MaterialsListArgs),
    /// 新建素材（POST /api/muse/materials）
    Create(MaterialWriteArgs),
    /// 全量更新素材（PUT /api/muse/materials/{id}，需携带全量字段）
    Update(MaterialUpdateArgs),
    /// 删除素材（DELETE /api/muse/materials/{id}；内置素材服务端拒绝）
    Delete {
        /// 素材 id
        id: String,
        /// 输出格式：human（摘要，默认）| json（完整信封）
        #[arg(long)]
        format: Option<String>,
    },
    /// 停用素材（退出抽卡池）
    Disable {
        /// 素材 id
        id: String,
        /// 输出格式：human（摘要，默认）| json（完整信封）
        #[arg(long)]
        format: Option<String>,
    },
    /// 启用素材
    Enable {
        /// 素材 id
        id: String,
        /// 输出格式：human（摘要，默认）| json（完整信封）
        #[arg(long)]
        format: Option<String>,
    },
}

#[derive(Debug, Clone, Args)]
pub struct MaterialsListArgs {
    /// 分类 id 过滤；缺省不筛
    #[arg(short = 'c', long)]
    pub category: Option<String>,
    /// 名称关键词（字面包含）
    #[arg(short = 'q', long)]
    pub keyword: Option<String>,
    /// 状态过滤：ENABLED|DISABLED；缺省不筛
    #[arg(long)]
    pub status: Option<String>,
    /// 排序：recent（默认，与服务端缺省一致）| name
    #[arg(long)]
    pub sort: Option<String>,
    /// 页码（从 1 起；超出时服务端夹取到设置 materials.page.size.max 对应的可用区间）
    #[arg(long)]
    pub page: Option<u32>,
    /// 每页条数；0 = 服务端设置默认（materials.page.size.default）；上限由设置 materials.page.size.max 决定，超出会被夹取
    #[arg(long)]
    pub size: Option<u32>,
    /// 输出格式：human（表格，默认）| json（完整信封）
    #[arg(long)]
    pub format: Option<String>,
}

/// 素材写入字段（create 与 update 共用；update 为 PUT 全量语义）。
#[derive(Debug, Clone, Args)]
pub struct MaterialWriteArgs {
    /// 分类 id（如 character）
    #[arg(long)]
    pub category: String,
    /// 名称
    #[arg(long)]
    pub name: String,
    /// 摘要
    #[arg(long)]
    pub summary: String,
    /// 标签（逗号分隔）
    #[arg(long, value_delimiter = ',')]
    pub tags: Vec<String>,
    /// 档案·外貌
    #[arg(long)]
    pub appearance: Option<String>,
    /// 档案·性格
    #[arg(long)]
    pub personality: Option<String>,
    /// 档案·背景经历
    #[arg(long)]
    pub background: Option<String>,
    /// 档案·能力技能
    #[arg(long)]
    pub abilities: Option<String>,
    /// 档案·习惯偏好
    #[arg(long)]
    pub habits: Option<String>,
    /// 档案·人际关系
    #[arg(long)]
    pub relations: Option<String>,
    /// 档案·当前状态（人物处境/事态进展；不提供即为空）
    #[arg(long)]
    pub current_status: Option<String>,
    /// 输出格式：human（摘要，默认）| json（完整信封）
    #[arg(long)]
    pub format: Option<String>,
}

/// 素材全量更新参数（PUT；id + 全量写入字段）。
#[derive(Debug, Clone, Args)]
pub struct MaterialUpdateArgs {
    /// 素材 id
    pub id: String,
    #[command(flatten)]
    pub write: MaterialWriteArgs,
}

/// 收藏管理子命令。
#[derive(Debug, Clone, Args)]
pub struct FavoritesArgs {
    #[command(subcommand)]
    pub command: FavoritesCommand,
}

#[derive(Debug, Clone, Subcommand)]
pub enum FavoritesCommand {
    /// 收藏列表（GET /api/muse/draws?favoriteOnly=true）
    List(DrawsArgs),
    /// 收藏/取消收藏（PATCH /api/muse/draws/{id}，body 带 favorite）
    Toggle {
        /// 抽卡历史 id
        id: String,
        /// 取消收藏（缺省为收藏）
        #[arg(long)]
        off: bool,
        /// 输出格式：human（摘要，默认）| json（完整信封）
        #[arg(long)]
        format: Option<String>,
    },
}

/// 同步离线写队列参数。
#[derive(Debug, Clone, Args)]
pub struct SyncArgs {
    /// 只报告队列状态，不推送任何条目
    #[arg(long)]
    pub status: bool,
    /// 丢弃已隔离（永久失败）的条目，让它们不再显示在队列里
    #[arg(long)]
    pub discard_failed: bool,
    /// 输出格式：human（摘要，默认）| json（完整信封）
    #[arg(long)]
    pub format: Option<String>,
}
/// 创作工程管理子命令（需求 FUNC-01「新建、归档/恢复」的客户端入口；服务端语义已实现）。
/// 2026-12-09 落地：此前服务端 archiveProject/restoreProject 已实现且在契约内，但 CLI 无 projects
/// 子命令、桌面端无入口 ⇒ 归档/恢复对用户完全不可达（误归档无法恢复）。
#[derive(Debug, Clone, Args)]
pub struct ProjectsArgs {
    #[command(subcommand)]
    pub command: ProjectsCommand,
}

#[derive(Debug, Clone, Subcommand)]
pub enum ProjectsCommand {
    /// 工程列表（GET /api/muse/projects；含 ACTIVE 与 ARCHIVED）
    List {
        /// 仅看已归档工程
        #[arg(long)]
        archived: bool,
        /// 输出格式：human（表格，默认）| json（完整信封）
        #[arg(long)]
        format: Option<String>,
    },
    /// 新建工程（POST /api/muse/projects）
    Create {
        /// 工程名（同用户内唯一）
        #[arg(long)]
        name: String,
        /// 工程说明
        #[arg(long)]
        description: Option<String>,
        /// 输出格式：human（摘要，默认）| json（完整信封）
        #[arg(long)]
        format: Option<String>,
    },
    /// 归档工程（POST /api/muse/projects/{id}?action=archive）：名下目的冻结
    Archive {
        /// 工程 id
        id: String,
        /// 输出格式：human（摘要，默认）| json（完整信封）
        #[arg(long)]
        format: Option<String>,
    },
    /// 恢复工程（POST /api/muse/projects/{id}?action=restore）：解除目的冻结
    Restore {
        /// 工程 id
        id: String,
        /// 输出格式：human（摘要，默认）| json（完整信封）
        #[arg(long)]
        format: Option<String>,
    },
}

#[derive(Debug, Clone, Args)]
pub struct ConfigArgs {
    #[command(subcommand)]
    pub command: ConfigCommand,
}

#[derive(Debug, Clone, Subcommand)]
pub enum ConfigCommand {
    /// 写回 profile 设置（合并写回，不动同 profile 其他键；token 打印脱敏）
    Set(ConfigSetArgs),
    /// 读取配置值（脱敏）；无 key 输出全部
    Get { key: Option<String> },
    /// 列出全部 profile（含默认）
    List,
}

#[derive(Debug, Clone, Args)]
pub struct ConfigSetArgs {
    /// profile 名
    pub profile: String,
    /// 服务地址（如 http://127.0.0.1:18765）
    #[arg(long)]
    pub server: Option<String>,
    /// 令牌；支持 "${ENV_VAR}" 插值写法（不明文落盘）
    #[arg(long)]
    pub token: Option<String>,
    /// 默认分类（逗号分隔）
    #[arg(long, value_delimiter = ',')]
    pub defaults_categories: Vec<String>,
    /// 默认轮数
    #[arg(long)]
    pub defaults_rounds: Option<u32>,
    /// 默认输出格式（human|markdown|json|text）
    #[arg(long)]
    pub defaults_format: Option<String>,
}
