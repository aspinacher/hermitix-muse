//! 抽卡离线执行域（CLI）：run_draw_offline（本地内核抽卡）/ 历史写入 / 偏好与目的解析 /
//! 输出文件写入 / 多轮执行。2026-12-07 自 commands.rs 拆出（规则 22：单文件 ≤800 行）。

//! 命令实现：health / bootstrap / categories / draw / draws / materials / favorites / config。
//! 退出码契约（docs/数据资料/归档/三端使用方式设计.md §5.3）：0 成功、2 用法/本地错误、3 连接失败、
//! 4 服务端业务拒绝（4xx 类信封）、5 服务端内部错误（5xx 类信封/解析失败）。

use crate::commands::{api_error, build_client, label_map, resolve_human_json_format, resolved, CommandError};
use muse_core::{
    offline::{
        offline_purpose_categories,
        prefs::{narrow_preferences, offline_preference_select, parse_preference, LoadedPref, PreferenceSettings},
        tags::{apply_tag_filter, resolve_tag_filter, TagIndex},
        OfflineCategory, OfflineDraw, OfflineError,
    },
    Bootstrap, Purpose,
};
use std::fs;
use std::io::Write;

use crate::cache::BootstrapCache;
use crate::cli::{Cli, DrawsArgs};
use crate::config::MuseConfig;
use crate::output::{render_draws, render_envelope, CliFormat};
use crate::output_offline::{render_draw_offline, render_draw_offline_json};

// 退出码契约与展示层缺省只在 commands.rs 定义一次（单一真源）：
// 本模块原先另存一份同值常量，属「同一概念两处存储」——改一处漏另一处即产生口径漂移。
use crate::commands::{EXIT_BUSINESS, EXIT_OK, EXIT_USAGE};

/// 历史列表展示层缺省条数（与 format=human 同级的展示层缺省，可被 --limit 覆盖；
/// 服务端另按设置 history.query.limit.max 夹取区间）。定义在 commands.rs，此处仅引用。
use crate::commands::DISPLAY_HISTORY_LIMIT;

/// 离线抽卡入参（具名字段，避免 9 个位置参数错位）。
pub(crate) struct OfflineDrawRequest<'a> {
    pub args: &'a crate::cli::DrawArgs,
    pub bootstrap: &'a Bootstrap,
    pub cache: &'a BootstrapCache,
    pub categories: &'a [String],
    pub purpose: Option<&'a str>,
    pub count: u32,
    pub format: CliFormat,
    pub preference_ids: &'a [String],
    pub tags: &'a [String],
}

/// 离线抽卡（S3/S4/S5）：本地缓存 bootstrap + 池快照 + 偏好快照（+ 目的快照）→ offline_preference_select → 本地渲染。
/// 与远程 draw 同一确定性内核（muse-core oracle 向量守护，双夹具 ≥1000 组逐字节一致）；
/// 无偏好链时自动退化为均匀路径（与 offline_uniform_select 同构同果）。
/// S5 目的通道：purpose 有值时分类与候选池由目的词条组装（分类顺序 = 词条序列首现顺序，
/// 服务端 purposePool LinkedHashMap 口径；共享随机流按此序消费），偏好装载 scope 收窄到该目的桶+全局桶。
/// S7 标签筛选：tags 非空 = legacy 通道多标签 AND 筛选（与目的互斥已在本地前置拒收）；
/// 装载不消耗随机数（复现语义不受影响，服务端口径），指纹按裁剪后的池计算（与服务端同参一致）。
///
/// 入参收敛为 [`OfflineDrawRequest`]：原先 9 个位置参数超过 clippy 阈值（7），
/// 且「分类/偏好 ID/标签」等同类参数靠位置对齐易错位——改为具名字段后调用点自解释。
pub(crate) fn run_draw_offline(request: OfflineDrawRequest<'_>) -> Result<i32, CommandError> {
    let OfflineDrawRequest { args, bootstrap, cache, categories, purpose, count, format, preference_ids, tags } = request;
    // 离线不内置随机熵源：缺省种子即显式失败（保证同参本地可复现；远程缺省种子由服务端产生）
    let seed = args.seed.ok_or_else(|| CommandError::usage("离线模式必须显式 --seed（本地不内置随机源，保证同参可复现）"))?;
    let snapshot = cache
        .pools
        .as_ref()
        .ok_or_else(|| CommandError::usage("离线模式需要池快照：先运行 musectl bootstrap --with-pools（当前缓存无池快照）"))?;
    // 偏好装载（S4）：权重钳制设置来自 bootstrap（数据驱动）；偏好行来自缓存快照。
    // 偏好快照缺失（旧缓存/未跑 --with-pools）显式失败，不静默按「无偏好」抽卡（与远程结果分叉）。
    let pref_snapshot = cache
        .preferences
        .as_ref()
        .ok_or_else(|| CommandError::usage("离线模式需要偏好快照：先运行 musectl bootstrap --with-pools（当前缓存无偏好快照）"))?;
    let settings = PreferenceSettings::from_settings(&bootstrap.settings).ok_or_else(|| {
        CommandError::usage(
            "bootstrap 未下发偏好权重设置（preference.weight.min / preference.weight.max / preference.cap.max），离线偏好抽卡无法进行",
        )
    })?;
    // 标签筛选装载（S7）：解析顺序在偏好装载之前（服务端 MuseService.draw 1586 行先于 1588 行）；
    // 装载不消耗随机数，故顺序不影响复现一致。快照缺失/名称未知 = 缓存口径（exit 2 + 刷新提示）；
    // 停用/合并链断裂/无交集 = 缓存数据事实（exit 4，镜像服务端 400 文案逐字节）。
    let tag_filter: Option<(muse_core::offline::tags::TagFilter, TagIndex, u64)> = if tags.is_empty() {
        None
    } else {
        let tags_snapshot = cache
            .tags
            .as_ref()
            .ok_or_else(|| CommandError::usage("离线模式需要标签快照：先运行 musectl bootstrap --with-pools（当前缓存无标签快照）"))?;
        let max_tags = bootstrap.settings.get("draw.tags.max.count").copied().unwrap_or(0);
        let index = TagIndex::new(&tags_snapshot.tags);
        let filter = resolve_tag_filter(tags, &index, max_tags).map_err(map_offline_tag_error)?;
        Some((filter, index, tags_snapshot.fetched_at))
    };
    // 目的通道（S5）：先定位目的定义（缓存口径分叉），再让偏好装载 scope 随目的收窄。
    let (purpose_def, purpose_fetched_at): (Option<&Purpose>, Option<u64>) = match purpose {
        Some(purpose_id) => {
            let (definition, fetched_at) = resolve_offline_purpose(cache, purpose_id)?;
            (Some(definition), Some(fetched_at))
        }
        None => (None, None),
    };
    // 偏好装载（S4/S5，muse-core 单一真源）：缺省 = 本次抽卡目的桶+全局桶（legacy = 全局桶），
    // 与服务端 loadPreferences 同口径；显式 ID 校验 applicableTo。
    let selected_rows = narrow_preferences(&pref_snapshot.rows, preference_ids, purpose).map_err(|error| {
        match error {
            // 缓存陈旧/不适用：本地口径判定，刷新后同参可能成立（显式分叉于服务端 400）
            OfflineError::PreferenceNotApplicable { .. } => CommandError {
                exit_code: EXIT_USAGE,
                code: None,
                message: error.to_string(),
                trace_id: None,
                suggestion: Some("请先运行 musectl bootstrap --with-pools 刷新偏好快照，或改用当前可用的偏好 ID".to_string()),
            },
            other => CommandError::usage(other.to_string()),
        }
    })?;
    let loaded: Vec<LoadedPref> = selected_rows.iter().map(|row| parse_preference(row, &settings)).collect();
    let labels = label_map(bootstrap);
    // 池组装：legacy 通道按用户传入顺序直取快照池；目的通道按词条 ID 反查分类、首现顺序分组。
    let offline_categories = match purpose_def {
        Some(definition) => offline_purpose_categories(&definition.name, &definition.term_ids, &snapshot.pools, &labels)
            .map_err(map_offline_purpose_error)?,
        None => {
            let mut assembled = Vec::with_capacity(categories.len());
            for id in categories {
                let pool = snapshot.pools.get(id).ok_or_else(|| {
                    CommandError::usage(format!("离线池快照缺少分类「{id}」：先运行 musectl bootstrap --with-pools 刷新"))
                })?;
                // 标签筛选（S7）：仅 legacy 通道（目的通道的池由词条组合已定，且与标签互斥）。
                // 先裁剪再进 select——服务端指纹同样基于裁剪后的池（MuseService.draw 1631 行 effective）。
                let label = labels.get(id).cloned().unwrap_or_else(|| id.clone());
                let pool = match &tag_filter {
                    None => pool.clone(),
                    Some((filter, index, _)) => apply_tag_filter(pool, &filter.groups, &label, index).map_err(map_offline_tag_error)?,
                };
                assembled.push(OfflineCategory { id: id.clone(), label, pool });
            }
            assembled
        }
    };
    let draw: OfflineDraw = match offline_preference_select(&offline_categories, &loaded, &settings, seed, count as usize) {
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
                suggestion: Some("请减少抽卡数量或先扩充该分类的词条池".to_string()),
            });
        }
        // 白名单/排除严格失败：与服务端 400 文案逐字节一致，镜像退出码 4
        Err(error @ (OfflineError::WhitelistTooSmall { .. } | OfflineError::ExcludeTooSmall { .. })) => {
            return Err(CommandError {
                exit_code: EXIT_BUSINESS,
                code: None,
                message: error.to_string(),
                trace_id: None,
                suggestion: Some("请放宽严格白名单/排除条件或扩充候选池后重试".to_string()),
            });
        }
        Err(OfflineError::InvalidCount) => {
            return Err(CommandError::usage("抽卡轮数必须大于 0"));
        }
        // 目的组装/装载类错误在更早阶段（组装、narrow_preferences）已分别映射，select 本身不产生；
        // 兜底防未来新增变体时此处编译断裂暴露未映射路径。
        Err(
            error @ (OfflineError::PurposeNoTerms { .. }
            | OfflineError::PurposeAllDisabled { .. }
            | OfflineError::PurposeDuplicateTerm { .. }
            | OfflineError::PreferenceNotApplicable { .. }),
        ) => {
            return Err(map_offline_purpose_error(error));
        }
        // 标签筛选变体（S7）在池裁剪阶段（apply_tag_filter）已拦截：此处仅为穷竭性兜底，
        // 与 map_offline_tag_error 同一分岔口径（缓存口径 exit 2 / 数据事实 exit 4）。
        Err(
            error @ (OfflineError::TagFilterDisabled
            | OfflineError::TagFilterTooMany { .. }
            | OfflineError::TagNotFound { .. }
            | OfflineError::TagDisabled { .. }
            | OfflineError::TagMergeChainBroken { .. }
            | OfflineError::TagMergeTargetMissing { .. }
            | OfflineError::TagNoIntersection { .. }),
        ) => {
            return Err(map_offline_tag_error(error));
        }
    };
    // 渲染口径：目的通道的 categories 传入实际组装出的分类 ID（json 审计用）；
    // 复现命令由 purpose 有无决定走 --purpose 还是 -c。
    let effective_categories: Vec<String> =
        if purpose_def.is_some() { offline_categories.iter().map(|category| category.id.clone()).collect() } else { categories.to_vec() };
    // 标签筛选归因（S7）：生效名称（trim + 忽略大小写去重保序）+ 标签快照拉取时间。
    let (tag_names, tags_fetched_at): (&[String], Option<u64>) = match &tag_filter {
        Some((filter, _, fetched_at)) => (filter.names.as_slice(), Some(*fetched_at)),
        None => (&[], None),
    };
    let text = match format {
        CliFormat::Human => render_draw_offline(
            &draw,
            &labels,
            &effective_categories,
            purpose,
            seed,
            args.explain,
            snapshot.fetched_at,
            preference_ids,
            pref_snapshot.fetched_at,
            purpose_fetched_at,
            tag_names,
            tags_fetched_at,
        ),
        CliFormat::Json => render_draw_offline_json(
            &draw,
            &effective_categories,
            purpose,
            seed,
            snapshot.fetched_at,
            preference_ids,
            pref_snapshot.fetched_at,
            purpose_fetched_at,
            tag_names,
            tags_fetched_at,
        ),
        CliFormat::Markdown | CliFormat::Text => {
            unreachable!("离线格式已在 resolve_draw_format 收窄")
        }
    };
    write_out(args.out.as_deref(), &text, seed)?;
    Ok(EXIT_OK)
}

/// 离线目的定位（S5）：缓存目的快照按 id 查找——
/// - 快照缺失：exit 2（缓存口径；旧缓存未同拉目的，刷新后即成立）；
/// - 目的不在快照：exit 2 + 刷新提示（与服务端 400「抽卡目的不存在或已停用」弱镜像：缓存陈旧分叉）；
/// - 目的已停用：exit 4 镜像服务端文案（缓存数据即事实，与服务端 400 逐字节一致）。
///
/// 返回（目的定义, 目的快照拉取时间）。
///
/// 已知偏差：服务端另有「项目归档 ⇒ 目的冻结」校验（requireActiveProject），离线不可复核。
fn resolve_offline_purpose<'a>(cache: &'a BootstrapCache, purpose_id: &str) -> Result<(&'a Purpose, u64), CommandError> {
    let snapshot = cache
        .purposes
        .as_ref()
        .ok_or_else(|| CommandError::usage("离线模式需要目的快照：先运行 musectl bootstrap --with-pools（当前缓存无目的快照）"))?;
    match snapshot.purposes.iter().find(|item| item.id == purpose_id) {
        None => Err(CommandError::usage(format!(
            "抽卡目的不存在（本地缓存口径）：{purpose_id}；如刚新建目的，请先运行 musectl bootstrap --with-pools 刷新缓存"
        ))),
        Some(purpose) if !purpose.enabled => Err(CommandError {
            exit_code: EXIT_BUSINESS,
            code: None,
            message: format!("抽卡目的不存在或已停用: {purpose_id}"),
            trace_id: None,
            suggestion: Some("请在管理目的面板启用该目的，或改用其他已启用的目的".to_string()),
        }),
        Some(purpose) => Ok((purpose, snapshot.fetched_at)),
    }
}

/// 离线目的组装错误 → 退出码（S5）：空词条/全停用/重复词条与服务端 400 文案逐字节一致，镜像 exit 4；
/// 其余（理论不可达）按本地用法错误兜底。
fn map_offline_purpose_error(error: OfflineError) -> CommandError {
    match error {
        OfflineError::PurposeNoTerms { .. } | OfflineError::PurposeAllDisabled { .. } | OfflineError::PurposeDuplicateTerm { .. } => {
            CommandError {
                exit_code: EXIT_BUSINESS,
                code: None,
                message: error.to_string(),
                trace_id: None,
                suggestion: Some("请在管理目的面板修正词条组合（补齐/启用词条、去掉重复项）后重试".to_string()),
            }
        }
        other => CommandError::usage(other.to_string()),
    }
}

/// 离线标签筛选错误 → 退出码（S7）。分岔口径与 S5 偏好/目的一致：
/// - 缓存口径（快照里没有这个名称）⇒ exit 2 + 刷新提示（刷新后同参可能成立，与服务端 400 弱镜像）；
/// - 缓存数据事实（已停用 / 合并链断裂 / 归一后无交集）⇒ exit 4，文案逐字节镜像服务端 400，不追加额外说明；
/// - 设置驱动的本地前置（未启用 / 超上限）⇒ exit 2（与 count 区间越界同一口径，validate_draw_params 已拦截，此处兜底）。
fn map_offline_tag_error(error: OfflineError) -> CommandError {
    match error {
        OfflineError::TagNotFound { name } => CommandError::usage(format!(
            "标签不存在（本地缓存口径）：{name}；如刚新建或重命名标签，请先运行 musectl bootstrap --with-pools 刷新缓存"
        )),
        OfflineError::TagDisabled { .. }
        | OfflineError::TagMergeChainBroken { .. }
        | OfflineError::TagMergeTargetMissing { .. }
        | OfflineError::TagNoIntersection { .. } => CommandError {
            exit_code: EXIT_BUSINESS,
            code: None,
            message: error.to_string(),
            trace_id: None,
            suggestion: Some("请检查标签是否已停用/合并，或放宽筛选组合后重试".to_string()),
        },
        other => CommandError::usage(other.to_string()),
    }
}

/// 输出落盘/stdout（远程与离线共用）。
pub(crate) fn write_out(out: Option<&std::path::Path>, text: &str, seed: i64) -> Result<(), CommandError> {
    match out {
        Some(path) => {
            if let Some(parent) = path.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent)
                        .map_err(|error| CommandError::usage(format!("创建输出目录失败（{}）：{error}", parent.display())))?;
                }
            }
            let mut file =
                fs::File::create(path).map_err(|error| CommandError::usage(format!("创建输出文件失败（{}）：{error}", path.display())))?;
            file.write_all(text.as_bytes())
                .map_err(|error| CommandError::usage(format!("写输出文件失败（{}）：{error}", path.display())))?;
            println!("已写入 {}（种子 {}）", path.display(), seed);
            Ok(())
        }
        None => {
            println!("{text}");
            Ok(())
        }
    }
}
pub(crate) fn run_draws(cli: &Cli, config: &MuseConfig, args: &DrawsArgs, favorite_only: bool) -> Result<i32, CommandError> {
    let resolved = resolved(cli, config);
    let client = build_client(&resolved)?;
    let format = resolve_human_json_format(args.format.as_ref(), cli.output.as_ref(), &resolved)?;
    let limit = args.limit.unwrap_or(DISPLAY_HISTORY_LIMIT);
    let (items, trace_id) = client.history_filtered_with_trace(limit, favorite_only).map_err(api_error)?;
    let text = match format {
        CliFormat::Human => render_draws(&items),
        _ => render_envelope(&items, trace_id.as_deref()),
    };
    println!("{text}");
    Ok(EXIT_OK)
}
