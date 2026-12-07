//! 命令实现：health / bootstrap / categories / draw / draws / materials / favorites / refresh / config。
//! 退出码契约（docs/三端使用方式设计.md §5.3）：0 成功、2 用法/本地错误、3 连接失败、
//! 4 服务端业务拒绝（4xx 类信封）、5 服务端内部错误（5xx 类信封/解析失败）。

use muse_core::{
    offline::{
        offline_purpose_categories,
        tags::{apply_tag_filter, resolve_tag_filter, TagIndex},
        prefs::{
            narrow_preferences, offline_preference_select, parse_preference, LoadedPref,
            PreferenceRow, PreferenceSettings,
        },
        OfflineCategory, OfflineDraw, OfflineError,
    },
    Bootstrap, DrawRequest, HistoryPatch, Material, MaterialInput, Purpose, RefreshRequest,
    Tag,
};
use muse_client::{MuseClient, MuseClientError};
use std::collections::HashMap;
use std::fs;
use std::io::Write;

use crate::cache::BootstrapCache;
use crate::draw_offline::{run_draw_offline, run_draws, write_out};
use crate::cli::{
    Cli, Command, ConfigSetArgs, DrawsArgs, FavoritesCommand, MaterialsCommand,
};
use crate::config::{mask_token, MuseConfig, Profile, Resolved, UsageError};
use crate::output::{
    render_delete, render_draw, render_draw_offline, render_draw_offline_json, render_draws,
    render_envelope,
    render_history_toggle, render_material, render_materials, render_refresh, request_format,
    CliFormat,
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
#[derive(Debug)]
pub struct CommandError {
    pub exit_code: i32,
    pub code: Option<i64>,
    pub message: String,
    pub trace_id: Option<String>,
}

impl CommandError {
    pub(crate) fn usage(message: impl Into<String>) -> CommandError {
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

pub(crate) fn api_error(error: MuseClientError) -> CommandError {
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
pub(crate) fn build_client(resolved: &Resolved) -> Result<MuseClient, CommandError> {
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

pub(crate) fn label_map(bootstrap: &Bootstrap) -> HashMap<String, String> {
    bootstrap
        .categories
        .iter()
        .map(|category| (category.id.clone(), category.label.clone()))
        .collect()
}

/// 非 draw 命令（列表/单结果）的格式解析：仅 human|json。
/// markdown/text 是 draw 的「服务端渲染文本透传」语义——列表响应没有服务端渲染文本，
/// 客户端不另造渲染源（单一渲染源原则）；profile defaults.format=markdown 时显式报错指引。
pub(crate) fn resolve_human_json_format(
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
                let purposes = sync_purposes(&client)?;
                // S7：标签快照与池/偏好/目的同批同拉（标签筛选离线 = 池快照 + 标签快照）
                let tags = sync_tags(&client)?;
                BootstrapCache::save_with_snapshots(
                    &bootstrap,
                    pools,
                    preferences.clone(),
                    purposes.clone(),
                    tags.clone(),
                )?;
                message.push_str(&format!(
                    "；池快照：{} 个分类共 {} 条启用词条；偏好快照：{} 条偏好（含目的桶，供 draw --offline --preference）；目的快照：{} 个目的（供 draw --offline --purpose）；标签快照：{} 个标签",
                    bootstrap.categories.len(),
                    total,
                    preferences.len(),
                    purposes.len(),
                    tags.len()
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
            // 离线：整缓存一次读入（bootstrap 数据 + 池/偏好/目的/标签四类快照），
            // 不建客户端、不需要 server/token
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
            // 抽卡目的（S5）：trim 去空 = 未指定；given 即目的通道——不再注入 profile 默认分类
            // （服务端 purposeId + categories 互斥；profile defaults 属于分类直传语义）。
            let purpose = resolve_draw_purpose(args)?;
            let categories = if purpose.is_some() {
                // 显式同传 -c 时保留 flag 值，交由本地前置校验报互斥（与服务端同一文案）
                let mut categories = args.categories.clone();
                categories.retain(|item| !item.trim().is_empty());
                categories
            } else {
                resolve_draw_categories(args, &resolved)?
            };
            let count = resolve_draw_rounds(args, &resolved, &bootstrap)?;
            // 标签筛选（S7）：三分隔符解析（trim 去空、不预去重）；全空 = 不筛选。
            // 互斥校验在下方前置校验段（目的/标签各一句，逐字节镜像服务端 400 文案）。
            let tags = parse_draw_tags(args);
            // 本地前置校验：分类直传/目的/标签通道走 validate_draw（六参校验链）+ 目的/标签互斥句，
            // 逐字节镜像服务端 400 文案。服务端仍会复校。
            validate_draw_params(&categories, purpose.as_deref(), count, &bootstrap, &tags)?;
            let format = resolve_draw_format(args, &resolved, cli.offline)?;
            // 偏好 ID（远程与离线共用同一清洗口径；缺省 None = 服务端/离线默认装载；
            let preference_ids = resolve_preference_ids(args)?;

            if cli.offline {
                let cache = cache.expect("离线分支缓存必已读入");
                return run_draw_offline(
                        args,
                        &bootstrap,
                        &cache,
                        &categories,
                        purpose.as_deref(),
                        count,
                        format,
                    preference_ids.as_deref().unwrap_or_default(),
                    &tags,
                );
            }

            let client = build_client(&resolved)?;
            let labels = label_map(&bootstrap);
            let request = DrawRequest {
                categories,
                // 标签筛选（S7）：解析后的列表原样下发（保留顺序、未去重——服务端自行按
                // 忽略大小写去重，客户端不预加工，避免改变 draw.tags.max.count 的 size 判定口径）；
                // clone 一份留给 render_draw 的复现命令回显（结果受筛选影响，复现必须带回显）。
                tags: tags.clone(),
                count,
                format: request_format(format),
                online: false,
                query: None,
                seed: args.seed,
                purpose_id: purpose.clone(),
                preference_ids: preference_ids.clone(),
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
                    &tags,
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

/// 偏好快照同步（bootstrap --with-pools）：全量偏好（无 purposeId 过滤 = 全局桶 + 各目的桶）；
/// 启用过滤与 scope 装载在离线抽卡时按 narrow_preferences 执行（服务端 draw 默认装载同口径）。
fn sync_preferences(client: &MuseClient) -> Result<Vec<PreferenceRow>, CommandError> {
    let preferences = client.preferences(None).map_err(api_error)?;
    Ok(preferences.iter().map(PreferenceRow::from).collect())
}

/// 目的快照同步（bootstrap --with-pools，S5）：目的定义 + 词条 ID 序列（API 顺序 = sort_order, material_id）；
/// 离线目的抽卡据此反查分类、按首现顺序组装池（与服务端 purposePool LinkedHashMap 同口径）。
fn sync_purposes(client: &MuseClient) -> Result<Vec<Purpose>, CommandError> {
    client.purposes().map_err(api_error)
}


/// 标签快照同步（bootstrap --with-pools）：结构化标签字典全量（含 MERGED/DISABLED 行）；
/// 标签筛选（--tags）按标签 ID 匹配，池快照词条只有名称串，故须名称 → ID 映射索引。
fn sync_tags(client: &MuseClient) -> Result<Vec<Tag>, CommandError> {
    client.tags().map_err(api_error)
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

/// draw 抽卡目的解析（S5）：trim 去空 = 未指定（None）；profile 层不设默认目的
/// （目的是显式通道选择，不应由配置隐式注入）。
fn resolve_draw_purpose(args: &crate::cli::DrawArgs) -> Result<Option<String>, CommandError> {
    match args.purpose.as_deref().map(str::trim) {
        Some("") => Ok(None),
        Some(value) => Ok(Some(value.to_string())),
        None => Ok(None),
    }
}

/// draw 标签筛选解析（S7）：按 `,` `，` `、` 三分隔符切分（与桌面端 parse_tag_filter 同口径），
/// trim 去空；**不做大小写去重**（服务端 `resolveTagFilterGroups` 自行按 `toLowerCase` 去重保序，
/// 且 `draw.tags.max.count` 上限按**原始 size** 判定——客户端预去重会改变该判定口径）；
/// 全空 = 不筛选（服务端空列表同义）。
/// clap 的 value_delimiter=',' 已切 ASCII 逗号，此处再切是为中文逗号/顿号（桌面端同款输入口径）。
pub(crate) fn parse_draw_tags(args: &crate::cli::DrawArgs) -> Vec<String> {
    args.tags
        .iter()
        .flat_map(|raw| raw.split([',', '，', '、']))
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(str::to_string)
        .collect()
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
/// purpose 有值即目的通道：与 categories 互斥、双缺亦拒（服务端三处 400 文案镜像）；
/// 标签筛选与目的互斥（服务端 1529 行：目的词条组合已定池）——本句在此镜像，
/// 因 muse-core::validate_draw 六参校验链不含 tags（桌面端无标签互斥输入，见 §65 决策 5）。
/// 标签数上限 draw.tags.max.count 亦在此前置（镜像服务端 resolveTagFilterGroups 400 文案，exit 2）；
/// 分类非空/条数上限/重复仅约束分类直传通道（目的通道的分类由目的词条推导）。
fn validate_draw_params(
    categories: &[String],
    purpose: Option<&str>,
    count: u32,
    bootstrap: &Bootstrap,
    tags: &[String],
) -> Result<(), CommandError> {
    let max_categories = bootstrap
        .settings
        .get("draw.categories.max")
        .copied()
        .unwrap_or(0) as u32;
    let min_count = bootstrap.settings.get("draw.count.min").copied().unwrap_or(0) as u32;
    let max_count = bootstrap.settings.get("draw.count.max").copied().unwrap_or(0) as u32;
    if max_categories == 0 || min_count == 0 || max_count == 0 {
        return Err(CommandError {
            exit_code: EXIT_USAGE,
            code: None,
            message: "bootstrap 未下发抽卡区间（draw.count.min / draw.count.max / draw.categories.max），无法校验参数".into(),
            trace_id: None,
        });
    }
    // 标签筛选与抽卡目的互斥（服务端 MuseService.draw 1529 行，逐字节；本地前置 ⇒ exit 2）。
    if purpose.is_some() && !tags.is_empty() {
        return Err(CommandError::usage("标签筛选与抽卡目的不能同时使用：目的词条组合已定池"));
    }
    // 标签数上限（服务端 resolveTagFilterGroups 按原始 size 判定；本地前置 ⇒ exit 2，用法错）。
    if !tags.is_empty() {
        let max_tags = bootstrap.settings.get("draw.tags.max.count").copied().unwrap_or(0);
        if max_tags <= 0 {
            return Err(CommandError::usage("标签筛选未启用"));
        }
        if tags.len() as i64 > max_tags {
            return Err(CommandError::usage(format!("标签筛选最多 {max_tags} 个")));
        }
    }
    // MuseError::Validation 的 Display 已带「抽卡参数无效：」前缀（与服务端信封 message 同构），不再叠加。
    muse_core::validate_draw(categories, purpose, count, min_count, max_categories, max_count)
        .map_err(|error| CommandError::usage(error.to_string()))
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

/// 离线抽卡（S3/S4/S5）：本地缓存 bootstrap + 池快照 + 偏好快照（+ 目的快照）→ offline_preference_select → 本地渲染。
/// 与远程 draw 同一确定性内核（muse-core oracle 向量守护，双夹具 ≥1000 组逐字节一致）；
/// 无偏好链时自动退化为均匀路径（与 offline_uniform_select 同构同果）。
/// S5 目的通道：purpose 有值时分类与候选池由目的词条组装（分类顺序 = 词条序列首现顺序，
/// 服务端 purposePool LinkedHashMap 口径；共享随机流按此序消费），偏好装载 scope 收窄到该目的桶+全局桶。
/// S7 标签筛选：tags 非空 = legacy 通道多标签 AND 筛选（与目的互斥已在本地前置拒收）；
/// 装载不消耗随机数（复现语义不受影响，服务端口径），指纹按裁剪后的池计算（与服务端同参一致）。
/// 历史列表（draws / favorites list 共用；favorite_only 区分收藏过滤）。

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
pub(crate) fn resolved(cli: &Cli, config: &MuseConfig) -> Resolved {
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