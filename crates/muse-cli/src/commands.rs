//! 命令实现：health / bootstrap / categories / draw / draws / materials / favorites / refresh / config。
//! 退出码契约（docs/三端使用方式设计.md §5.3）：0 成功、2 用法/本地错误、3 连接失败、
//! 4 服务端业务拒绝（4xx 类信封）、5 服务端内部错误（5xx 类信封/解析失败）。

use muse_core::{
    offline::{
        prefs::{
            global_enabled_default, offline_preference_select, parse_preference, LoadedPref,
            PreferenceRow, PreferenceSettings,
        },
        OfflineCategory, OfflineDraw, OfflineError,
    },
    Bootstrap, DrawRequest, HistoryPatch, Material, MaterialInput, RefreshRequest,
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
    render_delete, render_draw, render_draw_offline, render_draw_offline_json, render_draws,
    render_envelope, render_history_toggle, render_material, render_materials, render_refresh,
    request_format, CliFormat,
};

pub const EXIT_OK: i32 = 0;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_CONNECTION: i32 = 3;
pub const EXIT_BUSINESS: i32 = 4;
pub const EXIT_INTERNAL: i32 = 5;

/// 全局目的桶（服务端 `MuseService.GLOBAL_PURPOSE`）：CLI draw 无目的通道，偏好装载口径 = 全局启用偏好。
const GLOBAL_PURPOSE: &str = "*";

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
    if cli.offline {
        check_offline_command(&cli)?;
    }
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
        Command::Bootstrap(args) => {
            let client = build_client(&resolved(&cli, &config))?;
            let bootstrap = client.bootstrap().map_err(api_error)?;
            let mut message = format!(
                "bootstrap 已刷新：{} 个分类 / {} 项设置 / {} 个标签维度",
                bootstrap.categories.len(),
                bootstrap.settings.len(),
                bootstrap.tag_dimensions.len()
            );
            if args.with_pools {
                let pools = sync_pools(&client, &bootstrap)?;
                let total: usize = pools.values().map(Vec::len).sum();
                let preferences = sync_preferences(&client)?;
                BootstrapCache::save_with_snapshots(&bootstrap, pools, preferences.clone())?;
                message.push_str(&format!(
                    "；池快照：{} 个分类共 {} 条启用词条；偏好快照：{} 条全局偏好（供 draw --offline）",
                    bootstrap.categories.len(),
                    total,
                    preferences.len()
                ));
            } else {
                BootstrapCache::save(&bootstrap)?;
            }
            println!("{message}");
            Ok(EXIT_OK)
        }
        Command::Categories => {
            let bootstrap = if cli.offline {
                // 离线：仅读本地缓存（设计 §4.3），缺失即显式失败、不联网回退
                BootstrapCache::load().map(|cache| cache.data).ok_or_else(|| {
                    CommandError::usage(
                        "离线模式需要本地缓存：先联网运行一次 musectl bootstrap（--offline 不拉取服务端）",
                    )
                })?
            } else {
                let client = build_client(&resolved(&cli, &config))?;
                load_bootstrap(&client)?
            };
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
            // 离线：整缓存一次读入（bootstrap 数据 + 池快照 + 偏好快照），不建客户端、不需要 server/token
            let cache = if cli.offline {
                Some(BootstrapCache::load().ok_or_else(|| {
                    CommandError::usage(
                        "离线模式需要本地缓存：先联网运行 musectl bootstrap --with-pools（--offline 不拉取服务端）",
                    )
                })?)
            } else {
                None
            };
            let bootstrap = match &cache {
                Some(cache) => cache.data.clone(),
                None => {
                    let client = build_client(&resolved)?;
                    load_bootstrap(&client)?
                }
            };
            let categories = resolve_draw_categories(args, &resolved)?;
            let count = resolve_draw_rounds(args, &resolved, &bootstrap)?;
            validate_draw_params(&categories, count, &bootstrap)?;
            let format = resolve_draw_format(args, &resolved, cli.offline)?;
            // 偏好 ID（远程与离线共用同一清洗口径；缺省 None = 服务端/离线默认装载）
            let preference_ids = resolve_preference_ids(args)?;

            if cli.offline {
                let cache = cache.expect("离线分支缓存必已读入");
                return run_draw_offline(
                    args,
                    &bootstrap,
                    &cache,
                    &categories,
                    count,
                    format,
                    preference_ids.as_deref().unwrap_or_default(),
                );
            }

            let client = build_client(&resolved)?;
            let labels = label_map(&bootstrap);
            let request = DrawRequest {
                categories,
                tags: Vec::new(),
                count,
                format: request_format(format),
                online: false,
                query: None,
                seed: args.seed,
                purpose_id: None,
                preference_ids: preference_ids.clone(),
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
                CliFormat::Human | CliFormat::Markdown | CliFormat::Text => render_draw(
                    &response,
                    format,
                    &labels,
                    args.explain,
                    preference_ids.as_deref().unwrap_or_default(),
                ),
            };
            write_out(args.out.as_deref(), &text, response.seed)?;
            Ok(EXIT_OK)
        }
        Command::Draws(args) => run_draws(&cli, &config, args, false),
        Command::Materials(args) => run_materials(&cli, &config, args),
        Command::Favorites(args) => run_favorites(&cli, &config, args),
        Command::Refresh(args) => run_refresh(&cli, &config, args),
        Command::Config(config_args) => run_config(&cli, config, config_args.clone()),
    }
}

/// 离线模式命令门禁（设计 §4.3 语义缩减）：仅 draw/categories（与不涉服务端的 config）；
/// 其余命令需要服务端能力，显式拒绝（退出码 2）。
fn check_offline_command(cli: &Cli) -> Result<(), CommandError> {
    let rejection = match &cli.command {
        Command::Draw(_) | Command::Categories | Command::Config(_) => None,
        Command::Health => Some("health 需要探测服务端"),
        Command::Bootstrap(_) => Some("bootstrap 定义上从服务端拉取"),
        Command::Draws(_) => Some("抽卡历史需要服务端"),
        Command::Materials(_) => Some("素材读写需要服务端"),
        Command::Favorites(_) => Some("收藏需要服务端"),
        Command::Refresh(_) => Some("联网补全需要服务端"),
    };
    match rejection {
        Some(reason) => Err(CommandError::usage(format!(
            "离线模式仅支持 draw 与 categories（§4.3）：{reason}，请去掉 --offline"
        ))),
        None => Ok(()),
    }
}

/// 池快照同步（bootstrap --with-pools）：按分类分页拉取启用词条至拉齐 total；
/// 每页大小来自 bootstrap 设置 materials.page.size.max（数据驱动，客户端不内置分页缺省）。
fn sync_pools(
    client: &MuseClient,
    bootstrap: &Bootstrap,
) -> Result<HashMap<String, Vec<Material>>, CommandError> {
    let page_size = bootstrap
        .settings
        .get("materials.page.size.max")
        .copied()
        .unwrap_or(0) as u32;
    let mut pools: HashMap<String, Vec<Material>> = HashMap::new();
    for category in &bootstrap.categories {
        let mut collected: Vec<Material> = Vec::new();
        let mut page = 1u32;
        loop {
            let (snapshot, _trace) = client
                .materials_page_with_trace(
                    Some(category.id.as_str()),
                    None,
                    Some("ENABLED"),
                    "name",
                    page,
                    page_size,
                )
                .map_err(api_error)?;
            let total = snapshot.total as usize;
            let items_len = snapshot.items.len();
            collected.extend(snapshot.items);
            if collected.len() >= total || items_len == 0 {
                break;
            }
            page += 1;
        }
        pools.insert(category.id.clone(), collected);
    }
    Ok(pools)
}

/// 偏好快照同步（bootstrap --with-pools）：全局偏好（purposeId='*'）API 列表转离线行；
/// 「仅启用」过滤在离线装载时按 global_enabled_default 执行（服务端 draw 默认装载同口径）。
fn sync_preferences(client: &MuseClient) -> Result<Vec<PreferenceRow>, CommandError> {
    let preferences = client.preferences(Some(GLOBAL_PURPOSE)).map_err(api_error)?;
    Ok(preferences.iter().map(PreferenceRow::from).collect())
}

/// draw 偏好 ID 解析（远程与离线共用清洗口径）：--preference 缺省 = None（服务端/离线
/// 均走「该目的全部启用偏好」默认装载）；给定则 trim 去空项、保序去重，全空即用法错误。
/// 重复选择在客户端合并（ID 集合语义，保序），服务端 400「偏好不能重复选择」保留给 API 直连方。
fn resolve_preference_ids(args: &crate::cli::DrawArgs) -> Result<Option<Vec<String>>, CommandError> {
    if args.preference.is_empty() {
        return Ok(None);
    }
    let mut ids: Vec<String> = Vec::new();
    for raw in &args.preference {
        let id = raw.trim();
        if id.is_empty() {
            continue;
        }
        if !ids.iter().any(|value| value == id) {
            ids.push(id.to_string());
        }
    }
    if ids.is_empty() {
        return Err(CommandError::usage(
            "偏好 ID 不能为空：--preference 需要至少一个非空 ID（逗号分隔）",
        ));
    }
    Ok(Some(ids))
}

/// draw 分类解析：flag > profile defaults（环境变量链已在 resolved 内合并）。
fn resolve_draw_categories(
    args: &crate::cli::DrawArgs,
    resolved: &Resolved,
) -> Result<Vec<String>, CommandError> {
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
    Ok(categories)
}

/// draw 轮数：flag > profile defaults > bootstrap 设置 draw.rounds.default；再无显式失败。
fn resolve_draw_rounds(
    args: &crate::cli::DrawArgs,
    resolved: &Resolved,
    bootstrap: &Bootstrap,
) -> Result<u32, CommandError> {
    if let Some(value) = args.rounds.or(resolved.default_rounds) {
        return Ok(value);
    }
    bootstrap
        .settings
        .get("draw.rounds.default")
        .map(|value| *value as u32)
        .ok_or_else(|| {
            CommandError::usage(
                "未指定轮数：用 -r N、profile 的 defaults.rounds，或在库内配置 draw.rounds.default",
            )
        })
}

/// 本地前置校验（与服务端同一校验链 muse-core::validate_draw；服务端仍会复校）。
fn validate_draw_params(
    categories: &[String],
    count: u32,
    bootstrap: &Bootstrap,
) -> Result<(), CommandError> {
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
    muse_core::validate_draw(categories, count, max_categories, max_count)
        .map_err(|error| CommandError::usage(format!("抽卡参数无效：{error}")))
}

/// draw 输出格式解析；离线模式仅 human|json（markdown/text 为服务端渲染透传，不在离线口径内）。
fn resolve_draw_format(
    args: &crate::cli::DrawArgs,
    resolved: &Resolved,
    offline: bool,
) -> Result<CliFormat, CommandError> {
    let value = args
        .format
        .clone()
        .unwrap_or_else(|| resolved.default_format.clone());
    let format = CliFormat::parse(&value).ok_or_else(|| {
        CommandError::usage(format!("未知输出格式：{value}（human|markdown|json|text）"))
    })?;
    if offline && !matches!(format, CliFormat::Human | CliFormat::Json) {
        return Err(CommandError::usage(format!(
            "离线模式仅支持 human|json（{value} 为服务端渲染文本透传语义，离线无服务端渲染源；§4.3）"
        )));
    }
    Ok(format)
}

/// 离线抽卡（S3/S4）：本地缓存 bootstrap + 池快照 + 偏好快照 → offline_preference_select → 本地渲染。
/// 与远程 draw 同一确定性内核（muse-core oracle 向量守护，双夹具 ≥1000 组逐字节一致）；
/// 无偏好链时自动退化为均匀路径（与 offline_uniform_select 同构同果）。
fn run_draw_offline(
    args: &crate::cli::DrawArgs,
    bootstrap: &Bootstrap,
    cache: &BootstrapCache,
    categories: &[String],
    count: u32,
    format: CliFormat,
    preference_ids: &[String],
) -> Result<i32, CommandError> {
    // 离线不内置随机熵源：缺省种子即显式失败（保证同参本地可复现；远程缺省种子由服务端产生）
    let seed = args.seed.ok_or_else(|| {
        CommandError::usage("离线模式必须显式 --seed（本地不内置随机源，保证同参可复现）")
    })?;
    let snapshot = cache.pools.as_ref().ok_or_else(|| {
        CommandError::usage("离线模式需要池快照：先运行 musectl bootstrap --with-pools（当前缓存无池快照）")
    })?;
    // 偏好装载（S4）：权重钳制设置来自 bootstrap（数据驱动）；偏好行来自缓存快照。
    // 偏好快照缺失（旧缓存/未跑 --with-pools）显式失败，不静默按「无偏好」抽卡（与远程结果分叉）。
    let pref_snapshot = cache.preferences.as_ref().ok_or_else(|| {
        CommandError::usage(
            "离线模式需要偏好快照：先运行 musectl bootstrap --with-pools（当前缓存无偏好快照）",
        )
    })?;
    let settings = PreferenceSettings::from_settings(&bootstrap.settings).ok_or_else(|| {
        CommandError::usage(
            "bootstrap 未下发偏好权重设置（preference.weight.min / preference.weight.max / preference.cap.max），离线偏好抽卡无法进行",
        )
    })?;
    let selected_rows = narrow_offline_preferences(&pref_snapshot.rows, preference_ids)?;
    let loaded: Vec<LoadedPref> = selected_rows
        .iter()
        .map(|row| parse_preference(row, &settings))
        .collect();
    let labels = label_map(bootstrap);
    let mut offline_categories = Vec::with_capacity(categories.len());
    for id in categories {
        let pool = snapshot.pools.get(id).ok_or_else(|| {
            CommandError::usage(format!(
                "离线池快照缺少分类「{id}」：先运行 musectl bootstrap --with-pools 刷新"
            ))
        })?;
        offline_categories.push(OfflineCategory {
            id: id.clone(),
            label: labels.get(id).cloned().unwrap_or_else(|| id.clone()),
            pool: pool.clone(),
        });
    }
    let draw: OfflineDraw = match offline_preference_select(
        &offline_categories,
        &loaded,
        &settings,
        seed,
        count as usize,
    ) {
        Ok(draw) => draw,
        Err(OfflineError::PoolTooSmall { label, size, count }) => {
            // 与服务端同参数 400 业务拒绝同一语义：映射退出码 4；离线无联网生成回退能力（显式提示）
            return Err(CommandError {
                exit_code: EXIT_BUSINESS,
                code: None,
                message: format!(
                    "{}（离线模式无联网生成回退，请减少数量或先扩充词条池）",
                    OfflineError::PoolTooSmall { label, size, count }
                ),
                trace_id: None,
            });
        }
        // 白名单/排除严格失败：与服务端 400 文案逐字节一致，镜像退出码 4
        Err(
            error @ (OfflineError::WhitelistTooSmall { .. } | OfflineError::ExcludeTooSmall { .. }),
        ) => {
            return Err(CommandError {
                exit_code: EXIT_BUSINESS,
                code: None,
                message: error.to_string(),
                trace_id: None,
            });
        }
        Err(OfflineError::InvalidCount) => {
            return Err(CommandError::usage("抽卡轮数必须大于 0"));
        }
    };
    let text = match format {
        CliFormat::Human => render_draw_offline(
            &draw,
            &labels,
            categories,
            seed,
            args.explain,
            snapshot.fetched_at,
            preference_ids,
            pref_snapshot.fetched_at,
        ),
        CliFormat::Json => render_draw_offline_json(
            &draw,
            categories,
            seed,
            snapshot.fetched_at,
            preference_ids,
            pref_snapshot.fetched_at,
        ),
        CliFormat::Markdown | CliFormat::Text => unreachable!("离线格式已在 resolve_draw_format 收窄"),
    };
    write_out(args.out.as_deref(), &text, seed)?;
    Ok(EXIT_OK)
}

/// 离线偏好收窄：缺省（空）= 全部启用全局偏好（服务端 draw 默认装载同口径）；
/// 显式 ID 必须存在于缓存、启用且为全局桶（离线无目的通道）——否则显式失败并提示刷新
/// （本地缓存口径判定，与服务端 400「偏好不存在、已停用或不适用」弱镜像：缓存刷新后同参可能成立）。
/// 入参假定已经 resolve_preference_ids 清洗（trim/去空/保序去重）。
fn narrow_offline_preferences(
    rows: &[PreferenceRow],
    requested: &[String],
) -> Result<Vec<PreferenceRow>, CommandError> {
    if requested.is_empty() {
        return Ok(global_enabled_default(rows));
    }
    let mut selected: Vec<PreferenceRow> = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    for id in requested {
        match rows.iter().find(|row| &row.id == id) {
            Some(row) if row.enabled && row.purpose_id == GLOBAL_PURPOSE => selected.push(row.clone()),
            _ => missing.push(id.clone()),
        }
    }
    if !missing.is_empty() {
        return Err(CommandError::usage(format!(
            "偏好不存在、已停用或不适用于本次抽卡（本地缓存口径）：{}；如刚变更偏好，请先运行 musectl bootstrap --with-pools 刷新缓存",
            missing.join(", ")
        )));
    }
    Ok(selected)
}

/// 输出落盘/stdout（远程与离线共用）。
fn write_out(out: Option<&std::path::Path>, text: &str, seed: i64) -> Result<(), CommandError> {
    match out {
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
            println!("已写入 {}（种子 {}）", path.display(), seed);
            Ok(())
        }
        None => {
            println!("{text}");
            Ok(())
        }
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