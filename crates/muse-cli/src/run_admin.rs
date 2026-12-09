//! 词条管理 / 收藏 / 配置命令域（CLI）：materials/favorites/config 的执行与配置写入。
//! 2026-12-07 自 commands.rs 拆出（规则 22：单文件 ≤800 行）。

//! 命令实现：health / bootstrap / categories / draw / draws / materials / favorites / config。
//! 退出码契约（docs/数据资料/归档/三端使用方式设计.md §5.3）：0 成功、2 用法/本地错误、3 连接失败、
//! 4 服务端业务拒绝（4xx 类信封）、5 服务端内部错误（5xx 类信封/解析失败）。

use crate::commands::{api_error, build_client, material_input, resolve_human_json_format, resolved, CommandError};
use muse_core::HistoryPatch;

use crate::cli::{Cli, ConfigSetArgs, FavoritesCommand, MaterialsCommand};
use crate::config::{mask_token, MuseConfig, Profile};
use crate::draw_offline::run_draws;
use crate::output::{render_delete, render_envelope, render_history_toggle, render_material, render_materials, CliFormat};

// 退出码契约只在 commands.rs 定义一次（单一真源）：本模块原先另存一份同值常量，
// 属「同一概念两处存储」——改一处漏另一处即产生口径漂移。
use crate::commands::EXIT_OK;

/// 素材管理：list / create / update（PUT 全量）/ delete / enable / disable。
pub(crate) fn run_materials(cli: &Cli, config: &MuseConfig, args: &crate::cli::MaterialsArgs) -> Result<i32, CommandError> {
    let resolved = resolved(cli, config);
    let client = build_client(&resolved)?;
    match &args.command {
        MaterialsCommand::List(list) => {
            let format = resolve_human_json_format(list.format.as_ref(), cli.output.as_ref(), &resolved)?;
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
            let format = resolve_human_json_format(write.format.as_ref(), cli.output.as_ref(), &resolved)?;
            let (material, trace_id) = client.create_material_with_trace(&material_input(write)).map_err(api_error)?;
            let text = match format {
                CliFormat::Human => render_material(&material),
                _ => render_envelope(&material, trace_id.as_deref()),
            };
            print!("{text}");
            Ok(EXIT_OK)
        }
        MaterialsCommand::Update(update) => {
            let format = resolve_human_json_format(update.write.format.as_ref(), cli.output.as_ref(), &resolved)?;
            // 预览模式（--dry-run）：PUT 全量覆盖是最不可逆的操作（旧值不保留、无 undo），
            // 预览逐字段列出「将被改动/清空」的字段，**不发写请求**。
            if cli.dry_run {
                let input = material_input(&update.write);
                let preview = crate::run_dryrun::preview_update_material(&client, &update.id, &input).map_err(api_error)?;
                let text = match format {
                    CliFormat::Human => preview.render(),
                    _ => render_envelope(&preview, None),
                };
                print!("{text}");
                return Ok(EXIT_OK);
            }
            let (material, trace_id) = client.update_material_with_trace(&update.id, &material_input(&update.write)).map_err(api_error)?;
            let text = match format {
                CliFormat::Human => render_material(&material),
                _ => render_envelope(&material, trace_id.as_deref()),
            };
            print!("{text}");
            Ok(EXIT_OK)
        }
        MaterialsCommand::Delete { id, format } => {
            let format = resolve_human_json_format(format.as_ref(), cli.output.as_ref(), &resolved)?;
            // 预览模式（--dry-run）：只报告将删除什么，**不发写请求**。
            if cli.dry_run {
                let preview = crate::run_dryrun::preview_delete_material(&client, id).map_err(api_error)?;
                let text = match format {
                    CliFormat::Human => preview.render(),
                    _ => render_envelope(&preview, None),
                };
                print!("{text}");
                return Ok(EXIT_OK);
            }
            let (deleted, trace_id) = client.delete_material_with_trace(id).map_err(api_error)?;
            let text = match format {
                CliFormat::Human => render_delete(&deleted),
                _ => render_envelope(&deleted, trace_id.as_deref()),
            };
            println!("{text}");
            Ok(EXIT_OK)
        }
        MaterialsCommand::Disable { id, format } => {
            let format = resolve_human_json_format(format.as_ref(), cli.output.as_ref(), &resolved)?;
            // 预览模式（--dry-run）：只报告将停用什么，**不发写请求**。
            if cli.dry_run {
                let preview = crate::run_dryrun::preview_disable_material(&client, id).map_err(api_error)?;
                let text = match format {
                    CliFormat::Human => preview.render(),
                    _ => render_envelope(&preview, None),
                };
                print!("{text}");
                return Ok(EXIT_OK);
            }
            let (material, trace_id) = client.set_material_status_with_trace(id, false).map_err(api_error)?;
            let text = match format {
                CliFormat::Human => render_material(&material),
                _ => render_envelope(&material, trace_id.as_deref()),
            };
            print!("{text}");
            Ok(EXIT_OK)
        }
        MaterialsCommand::Enable { id, format } => {
            let format = resolve_human_json_format(format.as_ref(), cli.output.as_ref(), &resolved)?;
            let (material, trace_id) = client.set_material_status_with_trace(id, true).map_err(api_error)?;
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
pub(crate) fn run_favorites(cli: &Cli, config: &MuseConfig, args: &crate::cli::FavoritesArgs) -> Result<i32, CommandError> {
    match &args.command {
        FavoritesCommand::List(list) => run_draws(cli, config, list, true),
        FavoritesCommand::Toggle { id, off, format } => {
            let resolved = resolved(cli, config);
            // 离线模式：收藏切换入队（设值语义 ⇒ 可安全重放），联网后由 sync 推送。
            // 注意：入队检查必须在 build_client **之前**——离线时用户可能根本没配服务端地址，
            // 先建 client 会误报「未配置服务地址」。
            if let Some(operation_id) = crate::run_sync::enqueue_favorite_if_offline(cli, id, !off)? {
                println!("已离线排队：收藏切换（目标 {id}）。队列操作 {operation_id}；联网后运行 `musectl sync` 推送。", id = id);
                return Ok(EXIT_OK);
            }
            let client = build_client(&resolved)?;
            let format = resolve_human_json_format(format.as_ref(), cli.output.as_ref(), &resolved)?;
            let patch = HistoryPatch { favorite: Some(!off), note: None };
            let (updated, trace_id) = client.update_history_with_trace(id, &patch).map_err(api_error)?;
            let text = match format {
                CliFormat::Human => render_history_toggle(&updated),
                _ => render_envelope(&updated, trace_id.as_deref()),
            };
            print!("{text}");
            Ok(EXIT_OK)
        }
    }
}

pub(crate) fn run_config(cli: &Cli, mut config: MuseConfig, args: crate::cli::ConfigArgs) -> Result<i32, CommandError> {
    let path = cli.config.clone().unwrap_or_else(crate::config::default_config_path);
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
            let name = cli.profile.clone().unwrap_or_else(|| crate::config::profile_name(&config));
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
            println!("默认 profile：{}", crate::config::profile_name(&config));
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
    println!("  server = {}", profile.server.as_deref().unwrap_or("（未设置）"));
    println!("  token  = {}", profile.token.as_deref().map(mask_token).unwrap_or_else(|| "（未设置）".to_string()));
    println!(
        "  defaults.categories = {}",
        if profile.defaults.categories.is_empty() { "（未设置）".to_string() } else { profile.defaults.categories.join(",") }
    );
    println!("  defaults.rounds = {}", profile.defaults.rounds.map(|value| value.to_string()).unwrap_or_else(|| "（未设置）".to_string()));
    println!("  defaults.format = {}", profile.defaults.format.as_deref().unwrap_or("（未设置）"));
}
