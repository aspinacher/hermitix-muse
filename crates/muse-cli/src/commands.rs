//! 命令实现：health / bootstrap / categories / draw / draws / materials / favorites / refresh / config。
//! 退出码契约（docs/三端使用方式设计.md §5.3）：0 成功、2 用法/本地错误、3 连接失败、
//! 4 服务端业务拒绝（4xx 类信封）、5 服务端内部错误（5xx 类信封/解析失败）。

use muse_core::{
    Bootstrap, DrawRequest, HistoryPatch, MaterialInput, RefreshRequest,
};
use muse_client::{MuseClient, MuseClientError};
use std::collections::HashMap;
use std::fs;
use std::io::Write;

use crate::cache::BootstrapCache;
use crate::cli::{
    Cli, Command, ConfigSetArgs, DrawsArgs, FavoritesCommand, MaterialsCommand,
};
use crate::config::{mask_token, MuseConfig, Profile, Resolved, UsageError};
use crate::output::{
    render_delete, render_draw, render_draws, render_envelope, render_history_toggle,
    render_material, render_materials, render_refresh, request_format, CliFormat,
};

pub const EXIT_OK: i32 = 0;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_CONNECTION: i32 = 3;
pub const EXIT_BUSINESS: i32 = 4;
pub const EXIT_INTERNAL: i32 = 5;

/// 历史列表展示层缺省条数（与 format=human 同级的展示层缺省，可被 --limit 覆盖；
/// 服务端另夹取 1..100）。
pub const DISPLAY_HISTORY_LIMIT: u32 = 20;

/// 命令级错误：退出码 + stderr 摘要要素。
pub struct CommandError {
    pub exit_code: i32,
    pub code: Option<i64>,
    pub message: String,
    pub trace_id: Option<String>,
}

impl CommandError {
    fn usage(message: impl Into<String>) -> CommandError {
        CommandError {
            exit_code: EXIT_USAGE,
            code: None,
            message: message.into(),
            trace_id: None,
        }
    }
}

impl From<UsageError> for CommandError {
    fn from(value: UsageError) -> Self {
        CommandError::usage(value.0)
    }
}

/// 客户端错误 → 退出码（信封业务码按 HTTP 段位分 4/5；连接/URL 类 3；解析类 5）。
pub fn exit_code_of(error: &MuseClientError) -> i32 {
    match error {
        MuseClientError::InvalidUrl(_) | MuseClientError::Http(_) => EXIT_CONNECTION,
        MuseClientError::Json(_) => EXIT_INTERNAL,
        MuseClientError::Api { code, .. } => {
            if *code >= 500 || *code == -1 {
                EXIT_INTERNAL
            } else {
                EXIT_BUSINESS
            }
        }
    }
}

fn api_error(error: MuseClientError) -> CommandError {
    let exit_code = exit_code_of(&error);
    let (code, message, trace_id) = match error {
        MuseClientError::InvalidUrl(url) => (None, format!("服务地址无效：{url}"), None),
        MuseClientError::Http(source) => (None, format!("网络请求失败：{source}"), None),
        MuseClientError::Json(source) => (None, format!("响应解析失败：{source}"), None),
        MuseClientError::Api {
            code,
            message,
            trace_id,
        } => (Some(code), message, trace_id),
    };
    CommandError {
        exit_code,
        code,
        message,
        trace_id,
    }
}

/// 建客户端：server/token 缺失是本地配置错误（显式失败，不造内置默认值）。
fn build_client(resolved: &Resolved) -> Result<MuseClient, CommandError> {
    let server = resolved
        .server
        .clone()
        .ok_or_else(|| CommandError::usage("未配置服务地址：用 --server、MUSE_SERVER_URL 或 profile 的 server 字段"))?;
    let token = resolved
        .token
        .clone()
        .ok_or_else(|| CommandError::usage("未配置令牌：用 --token、MUSE_TOKEN 或 profile 的 token 字段"))?;
    MuseClient::new(server, token).map_err(api_error)
}

/// 拉取 bootstrap：优先本地缓存（未过期），否则服务端拉取并落缓存。
fn load_bootstrap(client: &MuseClient) -> Result<Bootstrap, CommandError> {
    if let Some(cached) = BootstrapCache::load() {
        return Ok(cached.data);
    }
    let fresh = client.bootstrap().map_err(api_error)?;
    BootstrapCache::save(&fresh)?;
    Ok(fresh)
}

fn label_map(bootstrap: &Bootstrap) -> HashMap<String, String> {
    bootstrap
        .categories
        .iter()
        .map(|category| (category.id.clone(), category.label.clone()))
        .collect()
}

/// 非 draw 命令（列表/单结果）的格式解析：仅 human|json。
/// markdown/text 是 draw 的「服务端渲染文本透传」语义——列表响应没有服务端渲染文本，
/// 客户端不另造渲染源（单一渲染源原则）；profile defaults.format=markdown 时显式报错指引。
fn resolve_human_json_format(
    args_format: Option<&String>,
    resolved: &Resolved,
) -> Result<CliFormat, CommandError> {
    let value = args_format
        .map(String::as_str)
        .unwrap_or(resolved.default_format.as_str());
    CliFormat::parse_list(value).ok_or_else(|| {
        CommandError::usage(format!(
            "该命令的 --format 仅支持 human|json（markdown/text 为 draw 服务端透传格式）：{value}"
        ))
    })
}

/// 写入字段 → MaterialInput（标签去空白去空项；PUT 全量语义复用同一构造）。
fn material_input(write: &crate::cli::MaterialWriteArgs) -> MaterialInput {
    MaterialInput {
        category: write.category.trim().to_string(),
        name: write.name.trim().to_string(),
        summary: write.summary.clone(),
        tags: write
            .tags
            .iter()
            .map(|tag| tag.trim().to_string())
            .filter(|tag| !tag.is_empty())
            .collect(),
        appearance: write.appearance.clone(),
        personality: write.personality.clone(),
        background: write.background.clone(),
        abilities: write.abilities.clone(),
        habits: write.habits.clone(),
        relations: write.relations.clone(),
        current_status: write.current_status.clone(),
    }
}

pub fn run(cli: Cli, config: MuseConfig) -> Result<i32, CommandError> {
    match &cli.command {
        Command::Health => {
            let client = build_client(&resolved(&cli, &config))?;
            match client.health() {
                Ok(health) => {
                    println!("{} ({})", health.status, health.service);
                    if health.status == "UP" {
                        Ok(EXIT_OK)
                    } else {
                        Err(CommandError {
                            exit_code: EXIT_INTERNAL,
                            code: None,
                            message: format!("服务状态异常：{}", health.status),
                            trace_id: None,
                        })
                    }
                }
                Err(error) => Err(api_error(error)),
            }
        }
        Command::Bootstrap => {
            let client = build_client(&resolved(&cli, &config))?;
            let bootstrap = client.bootstrap().map_err(api_error)?;
            BootstrapCache::save(&bootstrap)?;
            println!(
                "bootstrap 已刷新：{} 个分类 / {} 项设置 / {} 个标签维度",
                bootstrap.categories.len(),
                bootstrap.settings.len(),
                bootstrap.tag_dimensions.len()
            );
            Ok(EXIT_OK)
        }
        Command::Categories => {
            let client = build_client(&resolved(&cli, &config))?;
            let bootstrap = load_bootstrap(&client)?;
            let mut rows: Vec<(String, String, u64, u64)> = bootstrap
                .categories
                .iter()
                .map(|category| {
                    (
                        category.id.clone(),
                        category.label.clone(),
                        category.builtin_count,
                        category.cached_count,
                    )
                })
                .collect();
            rows.sort_by(|a, b| a.0.cmp(&b.0));
            println!("{:<28} {:<12} {:>8} {:>8}", "分类 id", "名称", "内置", "缓存");
            for (id, label, builtin, cached) in rows {
                println!("{id:<28} {label:<12} {builtin:>8} {cached:>8}");
            }
            Ok(EXIT_OK)
        }
        Command::Draw(args) => {
            let resolved = resolved(&cli, &config);
            let client = build_client(&resolved)?;
            let bootstrap = load_bootstrap(&client)?;
            let labels = label_map(&bootstrap);

            // 分类：flag > profile defaults（环境变量链已在 resolved 内合并）
            let mut categories = if !args.categories.is_empty() {
                args.categories.clone()
            } else {
                resolved.default_categories.clone()
            };
            categories.retain(|item| !item.trim().is_empty());
            if categories.is_empty() {
                return Err(CommandError::usage(
                    "未指定分类：用 -c a,b 或 profile 的 defaults.categories",
                ));
            }

            // 轮数：flag > profile defaults > bootstrap 设置 draw.rounds.default；再无显式失败
            let count = match args.rounds.or(resolved.default_rounds) {
                Some(value) => value,
                None => bootstrap
                    .settings
                    .get("draw.rounds.default")
                    .map(|value| *value as u32)
                    .ok_or_else(|| {
                        CommandError::usage(
                            "未指定轮数：用 -r N、profile 的 defaults.rounds，或在库内配置 draw.rounds.default",
                        )
                    })?,
            };

            // 本地前置校验（与服务端同一校验链 muse-core::validate_draw；服务端仍会复校）
            let max_categories = bootstrap
                .settings
                .get("draw.categories.max")
                .copied()
                .unwrap_or(0) as u32;
            let max_count = bootstrap.settings.get("draw.count.max").copied().unwrap_or(0) as u32;
            if max_categories == 0 || max_count == 0 {
                return Err(CommandError {
                    exit_code: EXIT_USAGE,
                    code: None,
                    message: "bootstrap 未下发抽卡上限（draw.categories.max / draw.count.max），无法校验参数".into(),
                    trace_id: None,
                });
            }
            if let Err(error) = muse_core::validate_draw(&categories, count, max_categories, max_count) {
                return Err(CommandError::usage(format!("抽卡参数无效：{error}")));
            }

            let format = match &args.format {
                Some(value) => CliFormat::parse(value).ok_or_else(|| {
                    CommandError::usage(format!("未知输出格式：{value}（human|markdown|json|text）"))
                })?,
                None => CliFormat::parse(&resolved.default_format).ok_or_else(|| {
                    CommandError::usage(format!("profile 默认格式无效：{}", resolved.default_format))
                })?,
            };

            let request = DrawRequest {
                categories,
                tags: Vec::new(),
                count,
                format: request_format(format),
                online: false,
                query: None,
                seed: args.seed,
                purpose_id: None,
                preference_ids: None,
                combo_id: None,
            };
            // §5.6 幂等重试：连接类失败（退出码 3）且已给定种子 ⇒ 网络层重试一次；--no-retry 可关
            let (response, trace_id) = match client.draw_with_trace(&request) {
                Ok(pair) => pair,
                Err(error) => {
                    if args.seed.is_some() && !args.no_retry && exit_code_of(&error) == EXIT_CONNECTION
                    {
                        eprintln!("连接失败；种子已给定，按幂等语义重试一次…");
                        client.draw_with_trace(&request).map_err(api_error)?
                    } else {
                        return Err(api_error(error));
                    }
                }
            };

            let text = match format {
                CliFormat::Json => render_envelope(&response, trace_id.as_deref()),
                CliFormat::Human | CliFormat::Markdown | CliFormat::Text => {
                    render_draw(&response, format, &labels, args.explain)
                }
            };
            match &args.out {
                Some(path) => {
                    if let Some(parent) = path.parent() {
                        if !parent.as_os_str().is_empty() {
                            fs::create_dir_all(parent).map_err(|error| {
                                CommandError::usage(format!(
                                    "创建输出目录失败（{}）：{error}",
                                    parent.display()
                                ))
                            })?;
                        }
                    }
                    let mut file = fs::File::create(path).map_err(|error| {
                        CommandError::usage(format!("创建输出文件失败（{}）：{error}", path.display()))
                    })?;
                    file.write_all(text.as_bytes()).map_err(|error| {
                        CommandError::usage(format!("写输出文件失败（{}）：{error}", path.display()))
                    })?;
                    println!("已写入 {}（种子 {}）", path.display(), response.seed);
                }
                None => println!("{text}"),
            }
            Ok(EXIT_OK)
        }
        Command::Draws(args) => run_draws(&cli, &config, args, false),
        Command::Materials(args) => run_materials(&cli, &config, args),
        Command::Favorites(args) => run_favorites(&cli, &config, args),
        Command::Refresh(args) => run_refresh(&cli, &config, args),
        Command::Config(config_args) => run_config(&cli, config, config_args.clone()),
    }
}

/// 历史列表（draws / favorites list 共用；favorite_only 区分收藏过滤）。
fn run_draws(
    cli: &Cli,
    config: &MuseConfig,
    args: &DrawsArgs,
    favorite_only: bool,
) -> Result<i32, CommandError> {
    let resolved = resolved(cli, config);
    let client = build_client(&resolved)?;
    let format = resolve_human_json_format(args.format.as_ref(), &resolved)?;
    let limit = args.limit.unwrap_or(DISPLAY_HISTORY_LIMIT);
    let (items, trace_id) = client
        .history_filtered_with_trace(limit, favorite_only)
        .map_err(api_error)?;
    let text = match format {
        CliFormat::Human => render_draws(&items),
        _ => render_envelope(&items, trace_id.as_deref()),
    };
    println!("{text}");
    Ok(EXIT_OK)
}

/// 素材管理：list / create / update（PUT 全量）/ delete / enable / disable。
fn run_materials(cli: &Cli, config: &MuseConfig, args: &crate::cli::MaterialsArgs) -> Result<i32, CommandError> {
    let resolved = resolved(cli, config);
    let client = build_client(&resolved)?;
    match &args.command {
        MaterialsCommand::List(list) => {
            let format = resolve_human_json_format(list.format.as_ref(), &resolved)?;
            let (page, trace_id) = client
                .materials_page_with_trace(
                    list.category.as_deref(),
                    list.keyword.as_deref(),
                    list.status.as_deref(),
                    // sort 缺省 recent：与服务端 parameter(query,"sort","recent") 一致（MuseHttpServer）
                    list.sort.as_deref().unwrap_or("recent"),
                    list.page.unwrap_or(1),
                    // size=0：服务端取设置 materials.page.size.default（客户端不内置分页缺省）
                    list.size.unwrap_or(0),
                )
                .map_err(api_error)?;
            let text = match format {
                CliFormat::Human => render_materials(&page),
                _ => render_envelope(&page, trace_id.as_deref()),
            };
            println!("{text}");
            Ok(EXIT_OK)
        }
        MaterialsCommand::Create(write) => {
            let format = resolve_human_json_format(write.format.as_ref(), &resolved)?;
            let (material, trace_id) = client
                .create_material_with_trace(&material_input(write))
                .map_err(api_error)?;
            let text = match format {
                CliFormat::Human => render_material(&material),
                _ => render_envelope(&material, trace_id.as_deref()),
            };
            print!("{text}");
            Ok(EXIT_OK)
        }
        MaterialsCommand::Update(update) => {
            let format = resolve_human_json_format(update.write.format.as_ref(), &resolved)?;
            let (material, trace_id) = client
                .update_material_with_trace(&update.id, &material_input(&update.write))
                .map_err(api_error)?;
            let text = match format {
                CliFormat::Human => render_material(&material),
                _ => render_envelope(&material, trace_id.as_deref()),
            };
            print!("{text}");
            Ok(EXIT_OK)
        }
        MaterialsCommand::Delete { id, format } => {
            let format = resolve_human_json_format(format.as_ref(), &resolved)?;
            let (deleted, trace_id) = client.delete_material_with_trace(id).map_err(api_error)?;
            let text = match format {
                CliFormat::Human => render_delete(&deleted),
                _ => render_envelope(&deleted, trace_id.as_deref()),
            };
            println!("{text}");
            Ok(EXIT_OK)
        }
        MaterialsCommand::Disable { id, format } => {
            let format = resolve_human_json_format(format.as_ref(), &resolved)?;
            let (material, trace_id) = client
                .set_material_status_with_trace(id, false)
                .map_err(api_error)?;
            let text = match format {
                CliFormat::Human => render_material(&material),
                _ => render_envelope(&material, trace_id.as_deref()),
            };
            print!("{text}");
            Ok(EXIT_OK)
        }
        MaterialsCommand::Enable { id, format } => {
            let format = resolve_human_json_format(format.as_ref(), &resolved)?;
            let (material, trace_id) = client
                .set_material_status_with_trace(id, true)
                .map_err(api_error)?;
            let text = match format {
                CliFormat::Human => render_material(&material),
                _ => render_envelope(&material, trace_id.as_deref()),
            };
            print!("{text}");
            Ok(EXIT_OK)
        }
    }
}

/// 收藏管理：list（favoriteOnly=true 历史）/ toggle（PATCH favorite 标志）。
fn run_favorites(cli: &Cli, config: &MuseConfig, args: &crate::cli::FavoritesArgs) -> Result<i32, CommandError> {
    match &args.command {
        FavoritesCommand::List(list) => run_draws(cli, config, list, true),
        FavoritesCommand::Toggle { id, off, format } => {
            let resolved = resolved(cli, config);
            let client = build_client(&resolved)?;
            let format = resolve_human_json_format(format.as_ref(), &resolved)?;
            let patch = HistoryPatch {
                favorite: Some(!off),
                note: None,
            };
            let (updated, trace_id) = client
                .update_history_with_trace(id, &patch)
                .map_err(api_error)?;
            let text = match format {
                CliFormat::Human => render_history_toggle(&updated),
                _ => render_envelope(&updated, trace_id.as_deref()),
            };
            print!("{text}");
            Ok(EXIT_OK)
        }
    }
}

/// 联网补全（POST /api/muse/materials/refresh）：categories 缺省 = 全部分类（服务端语义）；
/// limit 缺省不下发，由服务端取默认（OpenAPI default 20，上限 materials.refresh.limit.max）。
fn run_refresh(cli: &Cli, config: &MuseConfig, args: &crate::cli::RefreshArgs) -> Result<i32, CommandError> {
    let resolved = resolved(cli, config);
    let client = build_client(&resolved)?;
    let format = resolve_human_json_format(args.format.as_ref(), &resolved)?;
    let categories: Vec<String> = args
        .categories
        .iter()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .collect();
    let request = RefreshRequest {
        categories,
        query: args.query.clone(),
        limit: args.limit,
    };
    let (response, trace_id) = client.refresh_with_trace(&request).map_err(api_error)?;
    let text = match format {
        CliFormat::Human => render_refresh(&response),
        _ => render_envelope(&response, trace_id.as_deref()),
    };
    print!("{text}");
    Ok(EXIT_OK)
}

fn run_config(cli: &Cli, mut config: MuseConfig, args: crate::cli::ConfigArgs) -> Result<i32, CommandError> {
    let path = cli
        .config
        .clone()
        .unwrap_or_else(crate::config::default_config_path);
    match args.command {
        crate::cli::ConfigCommand::Set(set) => {
            apply_profile_set(&mut config, &set);
            config.save(&path)?;
            let profile = config.profile(&set.profile).cloned().unwrap_or_default();
            println!("profile「{}」已写入 {}", set.profile, path.display());
            print_profile(&set.profile, &profile);
            Ok(EXIT_OK)
        }
        crate::cli::ConfigCommand::Get { key } => {
            let name = cli
                .profile
                .clone()
                .unwrap_or_else(|| crate::config::profile_name(&config));
            match key.as_deref() {
                None => {
                    println!("default_profile = \"{}\"", crate::config::profile_name(&config));
                    println!("config_path = \"{}\"", path.display());
                    for (profile_name, profile) in &config.profiles {
                        print_profile(profile_name, profile);
                    }
                    Ok(EXIT_OK)
                }
                Some("default_profile") => {
                    println!("{}", crate::config::profile_name(&config));
                    Ok(EXIT_OK)
                }
                Some(key) => {
                    let profile = config.profile(&name).cloned().unwrap_or_default();
                    match key {
                        "server" => println!("{}", profile.server.unwrap_or_default()),
                        "token" => println!(
                            "{}",
                            profile
                                .token
                                .as_deref()
                                .map(mask_token)
                                .unwrap_or_default()
                        ),
                        "defaults.categories" => println!(
                            "{}",
                            profile.defaults.categories.join(",")
                        ),
                        "defaults.rounds" => println!(
                            "{}",
                            profile
                                .defaults
                                .rounds
                                .map(|value| value.to_string())
                                .unwrap_or_default()
                        ),
                        "defaults.format" => println!(
                            "{}",
                            profile.defaults.format.unwrap_or_default()
                        ),
                        other => {
                            return Err(CommandError::usage(format!(
                                "未知配置键：{other}（支持 default_profile / server / token / defaults.categories / defaults.rounds / defaults.format）"
                            )))
                        }
                    }
                    Ok(EXIT_OK)
                }
            }
        }
        crate::cli::ConfigCommand::List => {
            println!(
                "默认 profile：{}",
                crate::config::profile_name(&config)
            );
            for profile_name in config.profiles.keys() {
                println!("- {profile_name}");
            }
            Ok(EXIT_OK)
        }
    }
}

fn apply_profile_set(config: &mut MuseConfig, set: &ConfigSetArgs) {
    let profile: &mut Profile = config.profile_mut(&set.profile);
    if let Some(server) = &set.server {
        profile.server = Some(server.clone());
    }
    if let Some(token) = &set.token {
        profile.token = Some(token.clone());
    }
    if !set.defaults_categories.is_empty() {
        profile.defaults.categories = set.defaults_categories.clone();
    }
    if let Some(rounds) = set.defaults_rounds {
        profile.defaults.rounds = Some(rounds);
    }
    if let Some(format) = &set.defaults_format {
        profile.defaults.format = Some(format.clone());
    }
    if config.default_profile.is_none() {
        config.default_profile = Some(set.profile.clone());
    }
}

fn print_profile(name: &str, profile: &Profile) {
    println!("[profiles.{name}]");
    println!(
        "  server = {}",
        profile.server.as_deref().unwrap_or("（未设置）")
    );
    println!(
        "  token  = {}",
        profile
            .token
            .as_deref()
            .map(mask_token)
            .unwrap_or_else(|| "（未设置）".to_string())
    );
    println!(
        "  defaults.categories = {}",
        if profile.defaults.categories.is_empty() {
            "（未设置）".to_string()
        } else {
            profile.defaults.categories.join(",")
        }
    );
    println!(
        "  defaults.rounds = {}",
        profile
            .defaults
            .rounds
            .map(|value| value.to_string())
            .unwrap_or_else(|| "（未设置）".to_string())
    );
    println!(
        "  defaults.format = {}",
        profile.defaults.format.as_deref().unwrap_or("（未设置）")
    );
}

/// 解析优先级合并（flag > 环境变量 > profile defaults > 内置缺省）。
/// 环境变量插值（${VAR}）在 profile 值上生效。
pub fn resolved(cli: &Cli, config: &MuseConfig) -> Resolved {
    let profile_name = cli
        .profile
        .clone()
        .unwrap_or_else(|| crate::config::profile_name(config));
    let profile = config.profile(&profile_name).cloned().unwrap_or_default();
    Resolved {
        server: cli
            .server
            .clone()
            .or_else(|| profile.server.as_deref().map(crate::config::expand_env)),
        token: cli
            .token
            .clone()
            .or_else(|| profile.token.as_deref().map(crate::config::expand_env)),
        default_categories: if !cli.command_default_categories().is_empty() {
            cli.command_default_categories()
        } else {
            profile.defaults.categories
        },
        default_rounds: profile.defaults.rounds,
        default_format: profile.defaults.format.unwrap_or_else(|| "human".into()),
    }
}

impl Cli {
    /// draw 命令的分类 flag（仅 draw 子命令有；其他命令无分类语义）。
    fn command_default_categories(&self) -> Vec<String> {
        match &self.command {
            Command::Draw(args) => args.categories.clone(),
            _ => Vec::new(),
        }
    }
}