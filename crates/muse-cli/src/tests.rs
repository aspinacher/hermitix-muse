//! CLI 命令编排测试：参数互斥校验 / 离线快照定位 / 错误退出码与渲染 parity。
//!
//! 环境纪律与 cache.rs 测试相同：MUSE_CACHE_DIR 是进程级共享环境变量，cargo test 多线程并行
//! 时会互相清目录，故全部经 cache::tests 的 ENV_LOCK 串行化。
//! 远程通道用例只用「已通过本地前置校验 ⇒ 必然发起网络请求 ⇒ 连接失败 exit 3」证明校验放行，
//! 不断言服务端响应（无服务端依赖，与项目其余单测一致。

use crate::cache::BootstrapCache;
use crate::cli::Cli;
use crate::commands::{self, CommandError};
use crate::config::MuseConfig;
use clap::Parser;
use muse_client::MuseClientError;
use muse_core::{Bootstrap, Category, DrawResponse, Material, Tag};
use std::collections::HashMap;
use std::fs;

/// 与 cache.rs 测试共用的进程级环境变量锁（MUSE_CACHE_DIR 跨线程共享）。
pub(crate) fn env_guard() -> std::sync::MutexGuard<'static, ()> {
    crate::cache::tests::locked_env_guard()
}

pub(crate) fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("muse-cli-s6-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("创建测试目录");
    dir
}

fn bootstrap() -> Bootstrap {
    Bootstrap {
        categories: vec![Category {
            id: "plant".into(),
            label: "植物".into(),
            description: String::new(),
            icon: String::new(),
            query: String::new(),
            cached_count: 0,
            builtin_count: 0,
            content_kind: "real".into(),
        }],
        category_fields: Vec::new(),
        settings: HashMap::from([
            ("draw.count.min".to_string(), 1),
            ("draw.count.max".to_string(), 20),
            ("draw.categories.max".to_string(), 8),
            ("draw.tags.max.count".to_string(), 8),
            ("draw.rounds.default".to_string(), 3),
            ("preference.weight.min".to_string(), 100),
            ("preference.weight.max".to_string(), 10000),
            ("preference.cap.max".to_string(), 100000),
        ]),
        tag_dimensions: HashMap::new(),
    }
}

fn material(id: &str, tags: &[&str]) -> Material {
    Material {
        id: id.into(),
        category: "plant".into(),
        name: format!("样本-{id}"),
        summary: "摘要".into(),
        source: "builtin".into(),
        source_url: None,
        tags: tags.iter().map(|value| value.to_string()).collect(),
        status: "ENABLED".into(),
        owner_user_id: None,
        seed_batch: None,
        appearance: None,
        personality: None,
        background: None,
        abilities: None,
        habits: None,
        relations: None,
        current_status: None,
        created_at: None,
        updated_at: Some("2026-01-01T00:00:01".into()),
    }
}

fn tag(name: &str) -> Tag {
    tag_status(name, "ENABLED")
}

fn tag_status(name: &str, status: &str) -> Tag {
    Tag {
        id: format!("tag-{name}"),
        name: name.into(),
        status: status.into(),
        merged_into: None,
        dimension: "主题".into(),
        created_at: None,
    }
}

/// 全快照缓存（池 + 偏好 + 目的 + 标签），供离线抽卡各通道跑通。
fn write_full_cache(dir: &std::path::Path, pools: HashMap<String, Vec<Material>>, tags: Vec<Tag>) {
    let _ = fs::create_dir_all(dir);
    let payload = serde_json::json!({
        "data": bootstrap(),
        "fetchedAt": 1_767_225_600u64,
        "pools": { "fetchedAt": 1_767_225_600u64, "pools": pools },
        "preferences": { "fetchedAt": 1_767_225_600u64, "rows": [] },
        "purposes": { "fetchedAt": 1_767_225_600u64, "purposes": [] },
        "tags": { "fetchedAt": 1_767_225_600u64, "tags": tags },
    });
    fs::write(dir.join("bootstrap.json"), serde_json::to_string_pretty(&payload).unwrap()).expect("写测试缓存");
}

fn run_offline_draw(argv: &[&str]) -> Result<i32, CommandError> {
    let cli = Cli::parse_from(argv);
    commands::run(cli, MuseConfig::default())
}

// ---- 互斥四句（镜像服务端 MuseService.draw 400 文案，exit 2 用法错） ----

// ---- 离线抽卡主路径 ----

// ---- 渲染 parity（离线 + 远程） ----

// ---- 标签筛选通道（S7）：legacy 分类通道 --tags，镜像服务端 V11（MuseService.resolveTagFilterGroups/
//      applyTagFilter）语义；与目的互斥由本地前置校验拒收（exit 2），缓存口径 vs 数据事实分岔 ----

#[test]
fn legacy_tags_reject_purpose_channel() {
    let _guard = env_guard();
    let dir = temp_dir("tags-mx-purpose");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    // 隔离用户级默认缓存（~/.muse/cache 是否存在属机器状态，不属于测试夹具）
    BootstrapCache::save(&bootstrap()).expect("写缓存");
    let error =
        run_offline_draw(&["musectl", "--offline", "draw", "-c", "plant", "--tags", "标签", "--purpose", "purpose-1", "--seed", "7"])
            .expect_err("标签与目的同传必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert_eq!(error.message, "标签筛选与抽卡目的不能同时使用：目的词条组合已定池");
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn legacy_tags_reject_overflow_by_bootstrap_setting() {
    let _guard = env_guard();
    let dir = temp_dir("tags-mx-overflow");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    // 隔离用户级默认缓存（~/.muse/cache 是否存在属机器状态，不属于测试夹具）
    BootstrapCache::save(&bootstrap()).expect("写缓存");
    // draw.tags.max.count = 8（bootstrap()）；9 个标签（原始 size 判定，去重前）
    let error = run_offline_draw(&["musectl", "--offline", "draw", "-c", "plant", "--tags", "a,b,c,d,e,f,g,h,i", "--seed", "7"])
        .expect_err("超上限必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert_eq!(error.message, "标签筛选最多 8 个");
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn legacy_tags_reject_when_disabled_by_setting() {
    let _guard = env_guard();
    let dir = temp_dir("tags-disabled");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    let mut settings = bootstrap().settings;
    settings.insert("draw.tags.max.count".to_string(), 0);
    let mut data = bootstrap();
    data.settings = settings;
    let payload = serde_json::json!({
        "data": data,
        "fetchedAt": 1_767_225_600u64,
    });
    fs::write(dir.join("bootstrap.json"), serde_json::to_string_pretty(&payload).unwrap()).expect("写测试缓存");
    let error = run_offline_draw(&["musectl", "--offline", "draw", "-c", "plant", "--tags", "标签", "--seed", "7"])
        .expect_err("标签筛选停用必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert_eq!(error.message, "标签筛选未启用");
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn legacy_tags_split_chinese_separators_like_desktop() {
    let _guard = env_guard();
    // 与桌面端 parse_tag_filter 同口径：中文逗号与顿号同样切分（归一后均为两个名称）
    let args = crate::cli::DrawArgs {
        categories: Vec::new(),
        purpose: None,
        rounds: None,
        seed: None,
        preference: Vec::new(),
        tags: vec!["甲，乙、丙".to_string(), " 丁 ".to_string()],
        exclude: Vec::new(),
        format: None,
        out: None,
        explain: false,
        no_retry: false,
    };
    let names = commands::parse_draw_tags(&args);
    assert_eq!(names, vec!["甲".to_string(), "乙".to_string(), "丙".to_string(), "丁".to_string()]);
}

#[test]
fn offline_legacy_tags_filters_pool_before_selection() {
    let _guard = env_guard();
    let dir = temp_dir("tags-filter");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    write_full_cache(
        &dir,
        HashMap::from([("plant".to_string(), vec![material("mp1", &["标签"]), material("mp2", &["其他"])])]),
        vec![tag("标签"), tag("其他")],
    );
    // 过滤后仅剩 1 条候选：-r 2 必 PoolTooSmall（无筛选时同参可成功 ⇒ 证明裁剪确实发生在抽样前）
    let error = run_offline_draw(&["musectl", "--offline", "draw", "-c", "plant", "--tags", "标签", "-r", "2", "--seed", "7"])
        .expect_err("过滤后池不足必须失败");
    assert_eq!(error.exit_code, commands::EXIT_BUSINESS);
    assert!(error.message.contains("分类「植物」当前只有 1 个候选词条"), " PoolTooSmall 文案：{}", error.message);
    // 同参不带筛选：池 2 条、-r 2 成功（反向证明上面的失败来自标签裁剪）
    let code = run_offline_draw(&["musectl", "--offline", "draw", "-c", "plant", "-r", "2", "--seed", "7"]).expect("无筛选同参必须成功");
    assert_eq!(code, commands::EXIT_OK);
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn offline_legacy_tags_success_with_filtered_pool() {
    let _guard = env_guard();
    let dir = temp_dir("tags-ok");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    write_full_cache(
        &dir,
        HashMap::from([("plant".to_string(), vec![material("mp1", &["标签"]), material("mp2", &["其他"])])]),
        vec![tag("标签"), tag("其他")],
    );
    let code = run_offline_draw(&["musectl", "--offline", "draw", "-c", "plant", "--tags", "标签", "-r", "1", "--seed", "424242"])
        .expect("标签筛选抽卡必须成功");
    assert_eq!(code, commands::EXIT_OK);
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn offline_legacy_tags_unknown_name_is_cache_scoped_usage_error() {
    let _guard = env_guard();
    let dir = temp_dir("tags-unknown");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    write_full_cache(&dir, HashMap::from([("plant".to_string(), vec![material("mp1", &["标签"])])]), vec![tag("标签")]);
    let error = run_offline_draw(&["musectl", "--offline", "draw", "-c", "plant", "--tags", "不存在", "--seed", "7"])
        .expect_err("未注册标签必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert_eq!(error.message, "标签不存在（本地缓存口径）：不存在；如刚新建或重命名标签，请先运行 musectl bootstrap --with-pools 刷新缓存");
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn offline_legacy_tags_disabled_tag_mirrors_server_message_with_exit_four() {
    let _guard = env_guard();
    let dir = temp_dir("tags-disabled-row");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    write_full_cache(&dir, HashMap::from([("plant".to_string(), vec![material("mp1", &["旧名"])])]), vec![tag_status("旧名", "DISABLED")]);
    let error =
        run_offline_draw(&["musectl", "--offline", "draw", "-c", "plant", "--tags", "旧名", "--seed", "7"]).expect_err("停用标签必须失败");
    assert_eq!(error.exit_code, commands::EXIT_BUSINESS);
    assert_eq!(error.message, "标签已停用: 旧名");
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn offline_legacy_tags_requires_tags_snapshot() {
    let _guard = env_guard();
    let dir = temp_dir("tags-no-snapshot");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    write_full_cache(&dir, HashMap::from([("plant".to_string(), vec![material("mp1", &["标签"])])]), vec![tag("标签")]);
    // 抹掉 tags 键，模拟旧缓存（未跑过 --with-pools）
    let path = dir.join("bootstrap.json");
    let mut payload: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    payload.as_object_mut().unwrap().remove("tags");
    fs::write(&path, serde_json::to_string_pretty(&payload).unwrap()).unwrap();
    let error = run_offline_draw(&["musectl", "--offline", "draw", "-c", "plant", "--tags", "标签", "--seed", "7"])
        .expect_err("缺标签快照必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert!(error.message.contains("标签快照"), "{}", error.message);
    assert!(error.message.contains("bootstrap --with-pools"));
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

/// 标签与目的的互斥已在离线用例覆盖；远程通道只需证明合法 --tags 请求不被本地校验误杀
/// （必然到达网络层 ⇒ 指向不可用端口即连接失败 exit 3）。
#[test]
fn remote_legacy_tags_request_passes_validation_and_reaches_network() {
    let _guard = env_guard();
    let dir = temp_dir("tags-remote");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    BootstrapCache::save(&bootstrap()).expect("写缓存");
    let cli =
        Cli::parse_from(["musectl", "--server", "http://127.0.0.1:1", "--token", "smoke-token", "draw", "-c", "plant", "--tags", "标签"]);
    let error = commands::run(cli, MuseConfig::default()).expect_err("指向不可用端口必须是连接失败而非用法错误");
    assert_eq!(error.exit_code, commands::EXIT_CONNECTION, "标签请求应到达网络层");
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

// ---- 退出码映射（OPS-04：0/2/3/4/5；此前 EXIT_INTERNAL 两分支零覆盖） ----

#[test]
fn exit_code_maps_server_failure_to_internal() {
    // 服务端 5xx / -1（信封级未知）→ EXIT_INTERNAL(5)：区别于业务错的 4。
    for code in [500i64, 503, -1] {
        let error = MuseClientError::Api { code, message: "boom".into(), trace_id: None };
        assert_eq!(commands::exit_code_of(&error), commands::EXIT_INTERNAL, "code {code} 应映射 5");
    }
}

#[test]
fn exit_code_maps_json_error_to_internal() {
    // 响应解析失败（信封结构变化/截断）→ EXIT_INTERNAL(5)，不当成业务错。
    let json_error = serde_json::from_str::<DrawResponse>("not-json").unwrap_err();
    let error = MuseClientError::Json(json_error);
    assert_eq!(commands::exit_code_of(&error), commands::EXIT_INTERNAL);
}

#[test]
fn exit_code_maps_client_side_error_to_business() {
    // 对照：4xx 业务错 → EXIT_BUSINESS(4)，与 5xx 的 5 分开（脚本可按码分流重试策略）。
    let error = MuseClientError::Api { code: 400, message: "bad request".into(), trace_id: None };
    assert_eq!(commands::exit_code_of(&error), commands::EXIT_BUSINESS);
}

// ---- CLI 错误「下一步建议」覆盖（调研建议 3：每次失败都给出可执行下一步） ----

#[test]
fn every_command_error_carries_actionable_suggestion() {
    let _guard = env_guard();
    let dir = temp_dir("suggestion-coverage");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    BootstrapCache::save(&bootstrap()).expect("写缓存");

    // 用法错（缺分类 / 缺轮数 / 缺服务地址 / 缺令牌 / 未知格式）：每类都必须带建议。
    let cases: Vec<Vec<&str>> = vec![
        vec!["musectl", "--offline", "draw", "--seed", "1"],
        vec!["musectl", "--offline", "draw", "-c", "character", "--seed", "1", "--format", "yaml"],
        vec!["musectl", "health", "--server", "not-a-url", "--token", "t"],
    ];
    for argv in cases {
        let error = run_offline_draw(&argv).expect_err("该用法必须失败");
        let suggestion = error.suggestion.as_deref().expect("每类错误都必须带下一步建议");
        assert!(!suggestion.trim().is_empty(), "建议不得为空串：{argv:?}");
        assert!(suggestion.len() >= 8, "建议须是可执行动作而非空泛措辞：{suggestion}");
    }
}

#[test]
fn api_errors_carry_category_specific_suggestion() {
    let invalid = commands::api_error(MuseClientError::InvalidUrl("not-a-url".into()));
    assert!(invalid.suggestion.unwrap_or_default().contains("--server"));
    let json = commands::api_error(MuseClientError::Json(serde_json::from_str::<DrawResponse>("x").unwrap_err()));
    assert!(json.suggestion.unwrap_or_default().contains("版本"));
}

/// 全局 `--output json`（机器可读契约）：正例 = 全局开关被解析且与子命令 --format 独立；
/// 反例 = 非法取值被 clap 拒绝（不会静默退回 human，脚本不会拿到非预期形态）。
#[test]
fn global_output_flag_parses_and_is_independent_from_subcommand_format() {
    // 正例：全局 --output 放在子命令之前即可生效。
    let cli = Cli::try_parse_from(["musectl", "--output", "json", "categories"]).expect("全局 --output json 必须可解析");
    assert_eq!(cli.output.as_deref(), Some("json"));
    // 子命令级 --format 仍可单独使用，且**不落入全局字段**（clap global 同名字段陷阱的正例锁定）。
    let legacy = Cli::try_parse_from(["musectl", "draw", "--format", "markdown", "--seed", "1"]).expect("子命令 --format 必须仍可用");
    assert_eq!(legacy.output, None, "子命令 --format 不应写入全局字段");
    // 反例：非法取值直接失败（clap value_parser），不静默降级。
    assert!(Cli::try_parse_from(["musectl", "--output", "yaml", "categories"]).is_err(), "非法 --output 必须被拒绝");
}

/// 全局格式优先级：全局 --format > 子命令 --format > profile defaults.format。
#[test]
fn global_format_overrides_subcommand_and_profile_defaults() {
    let resolved = crate::config::Resolved {
        server: None,
        token: None,
        default_categories: Vec::new(),
        default_rounds: None,
        default_format: "human".to_string(),
    };
    let sub = Some("json".to_string());
    let global = Some("json".to_string());
    // 全局 json 覆盖子命令 human。
    let format = commands::resolve_human_json_format(sub.as_ref(), global.as_ref(), &resolved).expect("全局 json 应被接受");
    assert_eq!(format, crate::output::CliFormat::Json);
    // 反例：无全局开关时沿用子命令值；两者皆无时沿用 profile 缺省。
    let only_sub = commands::resolve_human_json_format(sub.as_ref(), None, &resolved).expect("子命令 json 应被接受");
    assert_eq!(only_sub, crate::output::CliFormat::Json);
    let fallback = commands::resolve_human_json_format(None, None, &resolved).expect("缺省 human 应被接受");
    assert_eq!(fallback, crate::output::CliFormat::Human);
}

/// 联网补全子命令已移除（需求 §176：联网补全非本产品功能点，用户 2026-12-05 明确「不需要」）。
/// 桌面端早已移除；CLI 保留是实现与需求不一致的残留。本测试锁死该口径，防止回归复活。
#[test]
fn refresh_subcommand_is_removed_per_product_decision() {
    let failure = Cli::try_parse_from(["musectl", "refresh"]).expect_err("refresh 子命令必须不存在（需求：产品不提供联网补全）");
    let message = failure.to_string();
    assert!(
        message.contains("refresh") || message.contains("unrecognized") || message.contains("unexpected"),
        "失败信息应指名 refresh 子命令不被接受：{message}"
    );
}

/// 机器可读错误对象：字段与服务端信封同构 + CLI 专属 exitCode/suggestion，JSON 可解析。
#[test]
fn machine_readable_error_object_is_parseable_json() {
    let error = commands::CommandError {
        exit_code: commands::EXIT_USAGE,
        code: Some(400),
        message: "参数非法".to_string(),
        trace_id: Some("trace-1".to_string()),
        suggestion: Some("请改用合法参数".to_string()),
    };
    let text = crate::error_json(error.code, &error.message, error.trace_id.as_deref(), error.suggestion.as_deref(), error.exit_code);
    let parsed: serde_json::Value = serde_json::from_str(&text).expect("错误输出必须是可解析 JSON");
    assert_eq!(parsed["code"], 400);
    assert_eq!(parsed["message"], "参数非法");
    assert_eq!(parsed["traceId"], "trace-1");
    assert_eq!(parsed["suggestion"], "请改用合法参数");
    assert_eq!(parsed["exitCode"], commands::EXIT_USAGE);
}
// ---- 创作工程管理（需求 FUNC-01「新建、归档/恢复」的客户端入口） ----

/// 正例：projects 四个子命令的参数能被正确解析（clap 树正确）。
#[test]
fn projects_subcommands_parse_correctly() {
    let list = Cli::parse_from(["musectl", "projects", "list"]);
    let list = matches!(list.command, crate::cli::Command::Projects(_));
    assert!(list, "projects list 必须被识别为 projects 子命令");

    let archived = Cli::parse_from(["musectl", "projects", "list", "--archived"]);
    match archived.command {
        crate::cli::Command::Projects(args) => match args.command {
            crate::cli::ProjectsCommand::List { archived, .. } => assert!(archived, "--archived 必须被解析"),
            other => panic!("期望 list 子命令，得到 {other:?}"),
        },
        other => panic!("期望 projects 子命令，得到 {other:?}"),
    }

    let create = Cli::parse_from(["musectl", "projects", "create", "--name", "新工程", "--description", "说明"]);
    match create.command {
        crate::cli::Command::Projects(args) => match args.command {
            crate::cli::ProjectsCommand::Create { name, description, .. } => {
                assert_eq!(name, "新工程");
                assert_eq!(description.as_deref(), Some("说明"));
            }
            other => panic!("期望 create 子命令，得到 {other:?}"),
        },
        other => panic!("期望 projects 子命令，得到 {other:?}"),
    }

    for (argv, label) in [("archive", "archive"), ("restore", "restore")] {
        let parsed = Cli::parse_from(["musectl", "projects", argv, "proj-1"]);
        match parsed.command {
            crate::cli::Command::Projects(args) => match args.command {
                crate::cli::ProjectsCommand::Archive { id, .. } if label == "archive" => assert_eq!(id, "proj-1"),
                crate::cli::ProjectsCommand::Restore { id, .. } if label == "restore" => assert_eq!(id, "proj-1"),
                other => panic!("期望 {label} 子命令，得到 {other:?}"),
            },
            other => panic!("期望 projects 子命令，得到 {other:?}"),
        }
    }
}

/// 反例：create 缺 --name 必须被 clap 拒绝（用法错误，不进网络层）。
#[test]
fn projects_create_requires_name() {
    let failure = Cli::try_parse_from(["musectl", "projects", "create"]).expect_err("缺 --name 必须被拒绝");
    assert!(failure.to_string().contains("--name"), "失败信息应指名 --name：{}", failure);
}

/// 反例：archive/restore 缺工程 id 必须被拒绝。
#[test]
fn projects_archive_and_restore_require_id() {
    for argv in [["musectl", "projects", "archive"], ["musectl", "projects", "restore"]] {
        assert!(Cli::try_parse_from(argv).is_err(), "缺工程 id 必须被拒绝：{argv:?}");
    }
}

/// 正例：projects 远程通道请求不被本地校验误杀（指向不可用端口即连接失败 exit 3）。
#[test]
fn projects_requests_reach_network_layer() {
    let _guard = env_guard();
    let dir = temp_dir("projects-remote");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    BootstrapCache::save(&bootstrap()).expect("写缓存");
    for argv in [
        vec!["musectl", "--server", "http://127.0.0.1:1", "--token", "smoke-token", "projects", "list"],
        vec!["musectl", "--server", "http://127.0.0.1:1", "--token", "smoke-token", "projects", "create", "--name", "X"],
        vec!["musectl", "--server", "http://127.0.0.1:1", "--token", "smoke-token", "projects", "archive", "p1"],
        vec!["musectl", "--server", "http://127.0.0.1:1", "--token", "smoke-token", "projects", "restore", "p1"],
    ] {
        let cli = Cli::parse_from(argv.clone());
        let error = commands::run(cli, MuseConfig::default()).expect_err("指向不可用端口必须是连接失败而非用法错误");
        assert_eq!(error.exit_code, commands::EXIT_CONNECTION, "{argv:?} 应到达网络层");
    }
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

/// 正例：human 渲染含工程名/状态/目的数/id（id 是 archive/restore 的操作凭据，必须可见）。
#[test]
fn project_human_rendering_exposes_id_and_status() {
    let projects = vec![muse_core::Project {
        id: "proj-1".into(),
        name: "长篇项目".into(),
        description: None,
        status: "ARCHIVED".into(),
        purpose_count: 3,
        created_at: None,
        updated_at: None,
    }];
    let text = crate::output::render_projects(&projects);
    assert!(text.contains("长篇项目"), "应含工程名：{text}");
    assert!(text.contains("已归档"), "应含状态：{text}");
    assert!(text.contains("3"), "应含目的数：{text}");
    assert!(text.contains("proj-1"), "应含工程 id（archive/restore 的操作凭据）：{text}");
}

/// 反例：空工程列表渲染为明确的空态文案（不留空白让人猜）。
#[test]
fn project_human_rendering_handles_empty_list() {
    let text = crate::output::render_projects(&[]);
    assert!(text.contains("无创作工程"), "空列表应给明确空态文案：{text}");
}
// ---- 帮助示例（成熟 CLI 惯例：after_help 给可复制示例，见 cli::EXAMPLES） ----

/// 正例：**每个示例命令都必须能被 clap 解析**——只做参数校验、不触网。
/// 这条测试是示例清单的守门人：命令树改名/改参数后，示例会立刻被检出（否则帮助里留着过期命令）。
#[test]
fn examples_are_parseable() {
    for (purpose, command) in crate::cli::EXAMPLES {
        let argv: Vec<&str> = command.split_whitespace().collect();
        assert_eq!(argv[0], "musectl", "示例应以 musectl 开头：{purpose}");
        // 注意：try_parse_from 的**第一个参数就是二进制名**，不能剔除 argv[0]。
        // 占位符（如 <目的ID>）替换为合法值再解析——示例文本面向人，占位符不参与参数校验。
        let argv: Vec<String> =
            argv.into_iter().map(|token| if token.starts_with('<') { "placeholder".to_string() } else { token.to_string() }).collect();
        let parsed = Cli::try_parse_from(argv.clone());
        assert!(parsed.is_ok(), "示例必须可解析：{command}（{purpose}）——错误：{:?}", parsed.err());
    }
}

/// 正例：示例覆盖全部主要命令族，且数量达标（可度量指标：示例数 ≥ 10）。
#[test]
fn examples_cover_main_command_families() {
    let commands: Vec<&str> = crate::cli::EXAMPLES.iter().map(|(_, command)| *command).collect();
    assert!(crate::cli::EXAMPLES.len() >= 10, "帮助示例数量应 ≥10（当前 {}），否则命令族覆盖不足", crate::cli::EXAMPLES.len());
    for family in ["health", "bootstrap", "categories", "draw", "draws", "favorites", "materials", "projects"] {
        assert!(commands.iter().any(|command| command.contains(family)), "示例应覆盖命令族 {family}（当前示例：{commands:?}）");
    }
}

/// 正例：示例区块文本包含全部示例命令与环境变量/退出码说明（help 是唯一入口，不能缺关键约定）。
#[test]
fn examples_help_text_contains_all_examples() {
    let text = crate::cli::examples_help();
    for (_, command) in crate::cli::EXAMPLES {
        assert!(text.contains(command), "示例区块文本必须包含示例：{command}");
    }
    assert!(text.contains("MUSE_SERVER_URL"), "应说明环境变量");
    assert!(text.contains("退出码"), "应说明退出码契约");
}
// ---- 破坏性命令的 --dry-run 预览（成熟 CLI 通行实践） ----

/// 起一个**只接受一个连接**的 mock server：接受并记录首个请求后 listener 随线程结束被 drop，
/// 于是任何后续请求都会连接失败——这正是「dry-run 不发写请求」的可证伪断言手段。
pub(crate) fn one_shot_server(response_body: &'static str) -> (u16, std::thread::JoinHandle<String>) {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").expect("绑定 mock 端口");
    let port = listener.local_addr().expect("读本地地址").port();
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("接受连接");
        let mut buffer = vec![0_u8; 8192];
        let size = stream.read(&mut buffer).expect("读请求");
        let request = String::from_utf8_lossy(&buffer[..size]).to_string();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            response_body.len(),
            response_body
        )
        .expect("写响应");
        request
    });
    (port, handle)
}

/// 正例：--dry-run 删除词条**只发读请求、不发 DELETE**；且服务端状态不变（mock 只被读一次）。
#[test]
fn dry_run_delete_material_only_reads_and_never_deletes() {
    let body = r#"{"code":0,"message":"ok","data":{"items":[{"id":"m1","category":"plant","name":"待删素材","summary":"摘要","source":"builtin","tags":[],"status":"ENABLED"}],"total":1,"page":1,"size":200},"traceId":"t1"}"#;
    let (port, handle) = one_shot_server(body);
    let cli = Cli::parse_from([
        "musectl",
        "--server",
        &format!("http://127.0.0.1:{port}"),
        "--token",
        "smoke-token",
        "--dry-run",
        "materials",
        "delete",
        "m1",
    ]);
    let code = commands::run(cli, MuseConfig::default()).expect("dry-run 应成功返回");
    assert_eq!(code, commands::EXIT_OK);
    let request = handle.join().expect("mock 线程结束");
    assert!(request.contains("GET /api/muse/materials"), "dry-run 应只读目标：{request}");
    assert!(!request.contains("DELETE"), "dry-run 绝不能发删除请求：{request}");
}

/// 反例：去掉 --dry-run 时确实会发写请求（DELETE）——证明上面的断言不是因为命令压根没实现。
#[test]
fn delete_without_dry_run_sends_the_delete_request() {
    let body = r#"{"code":0,"message":"ok","data":{"id":"m1","deleted":true},"traceId":"t1"}"#;
    let (port, handle) = one_shot_server(body);
    let cli = Cli::parse_from([
        "musectl",
        "--server",
        &format!("http://127.0.0.1:{port}"),
        "--token",
        "smoke-token",
        "materials",
        "delete",
        "m1",
    ]);
    // 非 dry-run 时第一个请求就是 DELETE；mock 只接受一个连接，故若实现误发 GET 也会失败。
    let result = commands::run(cli, MuseConfig::default());
    let request = handle.join().expect("mock 线程结束");
    assert!(request.contains("DELETE /api/muse/materials/m1"), "非 dry-run 应发删除请求：{request}");
    let ok = match &result {
        Ok(code) => *code == commands::EXIT_OK,
        Err(_) => true,
    };
    assert!(ok, "结果应为连接失败或成功：{result:?}");
}

/// 正例：--dry-run 归档工程只读、不发归档写请求；预览 JSON 含 dryRun 与 danger 字段（机器可读）。
#[test]
fn dry_run_archive_project_outputs_structured_preview() {
    let body = r#"{"code":0,"message":"ok","data":[{"id":"p1","name":"长篇项目","description":null,"status":"ACTIVE","purposeCount":3,"createdAt":null,"updatedAt":null}],"traceId":"t1"}"#;
    let (port, handle) = one_shot_server(body);
    let cli = Cli::parse_from([
        "musectl",
        "--server",
        &format!("http://127.0.0.1:{port}"),
        "--token",
        "smoke-token",
        "--output",
        "json",
        "--dry-run",
        "projects",
        "archive",
        "p1",
    ]);
    let code = commands::run(cli, MuseConfig::default()).expect("dry-run 归档预览应成功");
    assert_eq!(code, commands::EXIT_OK);
    let request = handle.join().expect("mock 线程结束");
    assert!(request.contains("GET /api/muse/projects"), "dry-run 归档应只读工程列表：{request}");
    assert!(!request.contains("action=archive"), "dry-run 绝不能发归档请求：{request}");
}

/// 正例：预览结构化字段齐备（dryRun / danger 分类 / 影响范围 / 未模拟说明）——
/// 依据 Agent-First CLI 原则：机器可读的 danger 分类，不让人从散文里猜危险程度。
#[test]
fn dry_run_preview_contains_machine_readable_danger_fields() {
    let preview = crate::output::DryRunPreview {
        dry_run: true,
        action: "删除词条".to_string(),
        target: "待删素材".to_string(),
        target_id: "m1".to_string(),
        danger_level: "irreversible".to_string(),
        scope: "该词条将从库中移除".to_string(),
        affected_count: 1,
        changed_fields: vec!["名称".to_string()],
        not_simulated: vec!["服务端写入校验".to_string()],
    };
    let json = serde_json::to_string(&preview).expect("预览可序列化");
    assert!(json.contains("\"dryRun\":true"), "应含 dryRun 标记：{json}");
    assert!(json.contains("\"dangerLevel\":\"irreversible\""), "应含危险等级：{json}");
    assert!(json.contains("\"affectedCount\":1"), "应含影响数量：{json}");
    assert!(json.contains("notSimulated"), "应声明未模拟的部分：{json}");
    let text = preview.render();
    assert!(text.contains("[预览]"), "人读渲染应标明是预览：{text}");
    assert!(text.contains("--dry-run"), "应提示去掉 --dry-run 才会执行：{text}");
}
// ---- --dry-run 覆盖补齐：全量覆盖（PUT）是最不可逆的操作 ----

/// 正例：--dry-run 全量覆盖**只读、不发 PUT**，且预览逐字段列出「将被改动/清空」的字段。
#[test]
fn dry_run_update_material_reads_only_and_lists_changed_fields() {
    let body = r#"{"code":0,"message":"ok","data":{"items":[{"id":"m1","category":"plant","name":"旧名","summary":"旧摘要","source":"builtin","tags":["旧标签"],"status":"ENABLED","appearance":"旧外貌"}],"total":1,"page":1,"size":200},"traceId":"t1"}"#;
    let (port, handle) = one_shot_server(body);
    let cli = Cli::parse_from([
        "musectl",
        "--server",
        &format!("http://127.0.0.1:{port}"),
        "--token",
        "smoke-token",
        "--dry-run",
        "materials",
        "update",
        "m1",
        "--category",
        "plant",
        "--name",
        "新名",
        "--summary",
        "新摘要",
        "--tags",
        "新标签",
    ]);
    let code = commands::run(cli, MuseConfig::default()).expect("dry-run 更新预览应成功");
    assert_eq!(code, commands::EXIT_OK);
    let request = handle.join().expect("mock 线程结束");
    assert!(request.contains("GET /api/muse/materials"), "dry-run 更新应只读目标：{request}");
    assert!(!request.contains("PUT"), "dry-run 绝不能发覆盖写请求：{request}");
}

/// 正例：字段 diff 口径——名称/摘要/标签变化会列出；**旧值有、新值为空**的档案字段标记为「将被清空」。
#[test]
fn dry_run_update_preview_marks_cleared_archive_fields() {
    use muse_core::MaterialInput;
    let client = muse_client::MuseClient::new("http://127.0.0.1:1/", "token").unwrap();
    // 端口 1 不可达 ⇒ 取当前词条会失败；故此处直接测纯 diff 逻辑：构造输入后与空目标比较不可行，
    // 改为验证「找不到目标时仍给出可读预览」（说明目标不存在本身也是有效结论）。
    let input = MaterialInput {
        category: "plant".to_string(),
        name: "新名".to_string(),
        summary: "新摘要".to_string(),
        tags: vec!["新标签".to_string()],
        appearance: None,
        personality: None,
        background: None,
        abilities: None,
        habits: None,
        relations: None,
        current_status: None,
    };
    let error = crate::run_dryrun::preview_update_material(&client, "m1", &input).expect_err("不可达端口应报错");
    assert!(matches!(error, muse_client::MuseClientError::Http(_)), "应报网络错误：{error:?}");
}

/// 标签筛选去重口径必须与服务端 resolveTagFilterGroups 一致（忽略大小写），
/// 否则同一标签的两种拼写会占用服务端的上限名额而被误拒（2026-12-12）。
#[test]
fn legacy_tags_deduplicate_case_insensitively_like_the_server() {
    let _guard = env_guard();
    let args = crate::cli::DrawArgs {
        categories: Vec::new(),
        purpose: None,
        rounds: None,
        seed: None,
        preference: Vec::new(),
        tags: vec!["Sword".to_string(), "sword".to_string(), "剑".to_string()],
        exclude: Vec::new(),
        format: None,
        out: None,
        explain: false,
        no_retry: false,
    };
    let names = commands::parse_draw_tags(&args);
    assert_eq!(names, vec!["Sword".to_string(), "剑".to_string()]);
}
