//! musectl 命令行定义（clap derive）。命令树与全局开关见 docs/三端使用方式设计.md §5.1。

use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "musectl",
    version,
    about = "Hermitix Muse 命令行入口：健康检查 / 元数据 / 抽卡 / profile 管理",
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
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// 健康检查（GET /health）
    Health,
    /// 拉取分类与业务配置并刷新本地缓存
    Bootstrap,
    /// 列出素材分类（读本地缓存，缺失时自动拉取）
    Categories,
    /// 抽卡（远程；markdown/text 透传服务端渲染，json 输出完整信封）
    Draw(DrawArgs),
    /// profile 配置管理（~/.muse/config.toml）
    Config(ConfigArgs),
}

#[derive(Debug, Args)]
pub struct DrawArgs {
    /// 素材分类 id（逗号分隔可多值）；缺省读 profile defaults.categories
    #[arg(short = 'c', long, value_delimiter = ',')]
    pub categories: Vec<String>,
    /// 组合轮数；缺省读 bootstrap 设置 draw.rounds.default，再无则报错
    #[arg(short = 'r', long)]
    pub rounds: Option<u32>,
    /// 种子（给定即幂等，可网络层安全重试）
    #[arg(long, allow_hyphen_values = true)]
    pub seed: Option<i64>,
    /// 输出格式：human（本地表格，默认）| markdown | json（完整信封）| text
    #[arg(long)]
    pub format: Option<String>,
    /// 另存文件；缺省打印 stdout
    #[arg(long)]
    pub out: Option<PathBuf>,
    /// 结果后附 catalogFingerprint / 种子 / 算法（复现归因）
    #[arg(long)]
    pub explain: bool,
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