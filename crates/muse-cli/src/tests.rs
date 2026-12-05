//! 组合通道（S6）接线测试：命令编排互斥校验 / 离线快照定位 / 错误退出码与渲染 parity。
//!
//! 环境纪律与 cache.rs 测试相同：MUSE_CACHE_DIR 是进程级共享环境变量，cargo test 多线程并行
//! 时会互相清目录，故全部经 cache::tests 的 ENV_LOCK 串行化。
//! 远程通道用例只用「已通过本地前置校验 ⇒ 必然发起网络请求 ⇒ 连接失败 exit 3」证明校验放行，
//! 不断言服务端响应（无服务端依赖，与项目其余单测一致。

use crate::cache::BootstrapCache;
use crate::cli::Cli;
use crate::commands::{self, CommandError};
use crate::config::{Defaults, MuseConfig, Profile};
use crate::output::render_draw_offline_combo;
use clap::Parser;
use muse_core::offline::combo::ALGORITHM_COMBO;
use muse_core::{Bootstrap, Category, Combo, ComboSlot, Material, Tag};
use std::collections::HashMap;
use std::fs;

/// 与 cache.rs 测试共用的进程级环境变量锁（MUSE_CACHE_DIR 跨线程共享）。
fn env_guard() -> std::sync::MutexGuard<'static, ()> {
    crate::cache::tests::locked_env_guard()
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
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
        slot_name: None,
        created_at: None,
        updated_at: Some("2026-01-01T00:00:01".into()),
    }
}

fn combo(id: &str, status: &str, slot_count: u32, tag_filter: bool) -> Combo {
    Combo {
        id: id.into(),
        name: format!("组合-{id}"),
        description: None,
        status: status.into(),
        slots: vec![ComboSlot {
            slot_index: 0,
            name: "主角".into(),
            category_id: Some("plant".into()),
            tag_filter: if tag_filter {
                Some(muse_core::PreferenceTagRule {
                    include: vec!["tag-标签".into()],
                    exclude: Vec::new(),
                })
            } else {
                None
            },
            entry_ids: Vec::new(),
            count: slot_count,
        }],
        created_at: None,
        updated_at: None,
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

/// 全快照缓存（池 + 偏好 + 目的 + 组合 + 标签），供离线组合抽卡跑通。
/// 组合通道不读偏好/目的快照，但仍按 --with-pools 的真实形态写全五类（贴近生产缓存）。
fn write_full_cache(
    dir: &std::path::Path,
    pools: HashMap<String, Vec<Material>>,
    combos: Vec<Combo>,
    tags: Vec<Tag>,
) {
    let _ = fs::create_dir_all(dir);
    let payload = serde_json::json!({
        "data": bootstrap(),
        "fetchedAt": 1_767_225_600u64,
        "pools": { "fetchedAt": 1_767_225_600u64, "pools": pools },
        "preferences": { "fetchedAt": 1_767_225_600u64, "rows": [] },
        "purposes": { "fetchedAt": 1_767_225_600u64, "purposes": [] },
        "combos": { "fetchedAt": 1_767_225_600u64, "combos": combos },
        "tags": { "fetchedAt": 1_767_225_600u64, "tags": tags },
    });
    fs::write(
        dir.join("bootstrap.json"),
        serde_json::to_string_pretty(&payload).unwrap(),
    )
    .expect("写测试缓存");
}

fn run_offline_draw(argv: &[&str]) -> Result<i32, CommandError> {
    let cli = Cli::parse_from(argv);
    commands::run(cli, MuseConfig::default())
}

fn labels() -> HashMap<String, String> {
    HashMap::from([("plant".to_string(), "植物".to_string())])
}

/// 从缓存装配一份可复现的离线组合抽卡输入（测试渲染用）。
fn offline_combo_fixture() -> muse_core::offline::combo::OfflineComboDraw {
    let cache = BootstrapCache::load().expect("读回缓存");
    let pools = cache.pools.as_ref().unwrap().pools.clone();
    let combos = cache.combos.as_ref().unwrap().combos.clone();
    let tags = cache.tags.as_ref().unwrap().tags.clone();
    let combo = &combos[0];
    let tag_index = muse_core::offline::combo::TagIndex::new(&tags);
    muse_core::offline::combo::offline_combo_draw(combo, &pools, &tag_index, 424242)
        .expect("离线组合抽卡")
}

// ---- 组合通道互斥四句（镜像服务端 MuseService.draw 400 文案，exit 2 用法错） ----

#[test]
fn combo_channel_rejects_direct_categories() {
    let _guard = env_guard();
    let dir = temp_dir("combo-mx-cat");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    // 隔离用户级默认缓存（~/.muse/cache 是否存在属机器状态，不属于测试夹具）
    BootstrapCache::save(&bootstrap()).expect("写缓存");
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "--combo", "combo-1", "-c", "plant", "--seed", "7",
    ])
    .expect_err("组合通道同传 -c 必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert_eq!(error.message, "组合通道与直传分类互斥：请二选一");
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn combo_channel_rejects_purpose() {
    let _guard = env_guard();
    let dir = temp_dir("combo-mx-purpose");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    // 隔离用户级默认缓存（~/.muse/cache 是否存在属机器状态，不属于测试夹具）
    BootstrapCache::save(&bootstrap()).expect("写缓存");
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "--combo", "combo-1", "--purpose", "purpose-1", "--seed", "7",
    ])
    .expect_err("组合通道同传 --purpose 必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert_eq!(error.message, "组合通道与抽卡目的互斥：请二选一");
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn combo_channel_rejects_preference() {
    let _guard = env_guard();
    let dir = temp_dir("combo-mx-pref");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    // 隔离用户级默认缓存（~/.muse/cache 是否存在属机器状态，不属于测试夹具）
    BootstrapCache::save(&bootstrap()).expect("写缓存");
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "--combo", "combo-1", "--preference", "pref-1", "--seed", "7",
    ])
    .expect_err("组合通道同传 --preference 必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert_eq!(
        error.message,
        "组合通道暂不接入偏好链：偏好语义锚定目的，复合裁决随协调引擎定义"
    );
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn combo_channel_rejects_explicit_rounds_other_than_one() {
    let _guard = env_guard();
    let dir = temp_dir("combo-mx-rounds");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    // 隔离用户级默认缓存（~/.muse/cache 是否存在属机器状态，不属于测试夹具）
    BootstrapCache::save(&bootstrap()).expect("写缓存");
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "--combo", "combo-1", "-r", "2", "--seed", "7",
    ])
    .expect_err("组合通道 -r 2 必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert_eq!(error.message, "组合通道每次抽取一组组合卡，count 固定为 1");
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn combo_channel_missing_seed_is_usage_error() {
    let _guard = env_guard();
    let dir = temp_dir("combo-no-seed");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    // 隔离用户级默认缓存（~/.muse/cache 是否存在属机器状态，不属于测试夹具）
    BootstrapCache::save(&bootstrap()).expect("写缓存");
    let error = run_offline_draw(&["musectl", "--offline", "draw", "--combo", "combo-1"])
        .expect_err("离线缺 --seed 必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert!(error.message.contains("--seed"), "种子缺失提示：{}", error.message);
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

// ---- 离线快照前置检查（seed → pools → combos/tags → 定位组合） ----

#[test]
fn offline_combo_requires_pools_snapshot() {
    let _guard = env_guard();
    let dir = temp_dir("no-pools");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    BootstrapCache::save(&bootstrap()).expect("写缓存");
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "--combo", "combo-1", "--seed", "7",
    ])
    .expect_err("无池快照必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert!(error.message.contains("池快照"), "{}", error.message);
    assert!(error.message.contains("bootstrap --with-pools"));
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn offline_combo_requires_combos_snapshot() {
    let _guard = env_guard();
    let dir = temp_dir("no-combos");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    write_full_cache(
        &dir,
        HashMap::from([("plant".to_string(), vec![material("mp1", &["标签"])])]),
        Vec::new(),
        vec![tag("标签")],
    );
    // 抹掉 combos/tags 键，模拟旧缓存（未跑过 S6 的 --with-pools）
    let path = dir.join("bootstrap.json");
    let mut payload: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    payload.as_object_mut().unwrap().remove("combos");
    payload.as_object_mut().unwrap().remove("tags");
    fs::write(&path, serde_json::to_string_pretty(&payload).unwrap()).unwrap();
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "--combo", "combo-1", "--seed", "7",
    ])
    .expect_err("缺组合快照必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert!(error.message.contains("组合快照"), "{}", error.message);
    assert!(error.message.contains("bootstrap --with-pools 刷新缓存"));
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn offline_combo_requires_tags_snapshot() {
    let _guard = env_guard();
    let dir = temp_dir("no-tags");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    write_full_cache(
        &dir,
        HashMap::from([("plant".to_string(), vec![material("mp1", &["标签"])])]),
        vec![combo("combo-1", "ENABLED", 1, false)],
        Vec::new(),
    );
    let path = dir.join("bootstrap.json");
    let mut payload: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    payload.as_object_mut().unwrap().remove("tags");
    fs::write(&path, serde_json::to_string_pretty(&payload).unwrap()).unwrap();
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "--combo", "combo-1", "--seed", "7",
    ])
    .expect_err("缺标签快照必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert!(error.message.contains("标签快照"), "{}", error.message);
    assert!(error.message.contains("bootstrap --with-pools 刷新缓存"));
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn offline_combo_unknown_id_is_cache_scoped_usage_error() {
    let _guard = env_guard();
    let dir = temp_dir("unknown-combo");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    write_full_cache(
        &dir,
        HashMap::from([("plant".to_string(), vec![material("mp1", &["标签"])])]),
        vec![combo("combo-1", "ENABLED", 1, false)],
        vec![tag("标签")],
    );
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "--combo", "combo-absent", "--seed", "7",
    ])
    .expect_err("未知组合必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert_eq!(
        error.message,
        "组合不存在（本地缓存口径）：combo-absent；如刚变更组合，请先运行 musectl bootstrap --with-pools 刷新缓存"
    );
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn offline_combo_disabled_mirrors_server_message_with_exit_four() {
    let _guard = env_guard();
    let dir = temp_dir("disabled-combo");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    write_full_cache(
        &dir,
        HashMap::from([("plant".to_string(), vec![material("mp1", &["标签"])])]),
        vec![combo("combo-1", "DISABLED", 1, false)],
        vec![tag("标签")],
    );
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "--combo", "combo-1", "--seed", "7",
    ])
    .expect_err("停用组合必须失败");
    assert_eq!(error.exit_code, commands::EXIT_BUSINESS);
    assert_eq!(error.message, "组合已停用: 组合-combo-1");
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn offline_combo_slot_pool_too_small_mirrors_server_message_with_exit_four() {
    let _guard = env_guard();
    let dir = temp_dir("small-pool");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    write_full_cache(
        &dir,
        HashMap::from([("plant".to_string(), vec![material("mp1", &["标签"])])]),
        vec![combo("combo-1", "ENABLED", 2, false)],
        vec![tag("标签")],
    );
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "--combo", "combo-1", "--seed", "7",
    ])
    .expect_err("槽位池不足必须失败");
    assert_eq!(error.exit_code, commands::EXIT_BUSINESS);
    assert_eq!(
        error.message,
        "槽位「主角」仅有 1 个候选词条，无法无重复抽取 2 张；请调整槽位或补充词条"
    );
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

// ---- 离线组合抽卡主路径 ----

#[test]
fn offline_combo_draw_succeeds_with_default_rounds_and_tag_filter_slot() {
    let _guard = env_guard();
    let dir = temp_dir("combo-ok");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    write_full_cache(
        &dir,
        HashMap::from([(
            "plant".to_string(),
            vec![material("mp1", &["标签"]), material("mp2", &["其他"])],
        )]),
        vec![combo("combo-1", "ENABLED", 1, true)],
        vec![tag("标签"), tag("其他")],
    );
    // 不传 -r：组合通道缺省直接按 1 取值（不回落 bootstrap draw.rounds.default=3）
    let code = run_offline_draw(&[
        "musectl", "--offline", "draw", "--combo", "combo-1", "--seed", "424242",
    ])
    .expect("离线组合抽卡必须成功");
    assert_eq!(code, commands::EXIT_OK);
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn combo_channel_does_not_inherit_profile_default_categories() {
    let _guard = env_guard();
    let dir = temp_dir("combo-profile");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    write_full_cache(
        &dir,
        HashMap::from([("plant".to_string(), vec![material("mp1", &["标签"])])]),
        vec![combo("combo-1", "ENABLED", 1, false)],
        vec![tag("标签")],
    );
    // profile defaults.categories 非空：组合通道不得注入（注入即触发「与直传分类互斥」）
    let mut config = MuseConfig::default();
    config.default_profile = Some("local".into());
    config.profiles.insert(
        "local".into(),
        Profile {
            server: None,
            token: None,
            defaults: Defaults {
                categories: vec!["plant".into()],
                rounds: Some(3),
                format: Some("human".into()),
            },
        },
    );
    let cli = Cli::parse_from([
        "musectl", "--offline", "draw", "--combo", "combo-1", "--seed", "424242",
    ]);
    let code = commands::run(cli, config).expect("组合通道不得因 profile 默认分类而互斥失败");
    assert_eq!(code, commands::EXIT_OK);
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

/// 远程通道：本地前置校验放行 ⇒ 必然发起网络请求 ⇒ 指向不可用端口即连接失败（exit 3）。
/// 以此证明互斥校验没有把合法组合请求误杀（不断言服务端响应，单测不依赖服务端）。
#[test]
fn remote_combo_request_passes_validation_and_reaches_network() {
    let _guard = env_guard();
    let dir = temp_dir("combo-remote");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    BootstrapCache::save(&bootstrap()).expect("写缓存");
    let cli = Cli::parse_from([
        "musectl", "--server", "http://127.0.0.1:1", "--token", "smoke-token",
        "draw", "--combo", "combo-1",
    ]);
    let error = commands::run(cli, MuseConfig::default())
        .expect_err("指向不可用端口必须是连接失败而非用法错误");
    assert_eq!(error.exit_code, commands::EXIT_CONNECTION, "组合请求应到达网络层");
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

// ---- 渲染 parity（离线组合 + 远程组合） ----

#[test]
fn offline_combo_human_render_groups_items_by_slot() {
    let _guard = env_guard();
    let dir = temp_dir("combo-render");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    write_full_cache(
        &dir,
        HashMap::from([(
            "plant".to_string(),
            vec![material("mp1", &["标签"]), material("mp2", &["其他"])],
        )]),
        vec![combo("combo-1", "ENABLED", 1, true)],
        vec![tag("标签"), tag("其他")],
    );
    let draw = offline_combo_fixture();
    let cache = BootstrapCache::load().expect("读回缓存");
    let combo = cache.combos.as_ref().unwrap().combos[0].clone();
    let text = render_draw_offline_combo(&draw, &combo, &labels(), 424242, true, 1_767_225_600, 1_767_225_600);
    assert!(text.contains("离线 source: local"), "头部必须标注本地来源");
    assert!(text.contains("算法 java-random-c1"));
    assert!(text.contains("组合：combo-1 · 组合-combo-1"), "组合行须含 id + 名称");
    assert!(text.contains("槽位 · 主角"), "槽位分区徽章");
    assert!(text.contains("[植物] 样本-mp1"));
    assert!(text.contains("标签：标签"));
    assert!(text.contains("池快照拉取于 2026-01-01T00:00:00Z"));
    assert!(text.contains("标签快照拉取于 2026-01-01T00:00:00Z"));
    assert!(text.contains("catalogFingerprint: "), "组合通道指纹复用服务端同名字段");
    assert!(text.contains(
        "复现命令: musectl --offline draw --combo combo-1 --seed 424242 --format human"
    ));
    // 组合通道不接入偏好链：输出不得出现偏好语义
    assert!(!text.contains("偏好"), "组合渲染不得出现偏好链：{text}");
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn offline_combo_json_render_carries_snapshot_fingerprint_and_slot_names() {
    let _guard = env_guard();
    let dir = temp_dir("combo-render-json");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    write_full_cache(
        &dir,
        HashMap::from([("plant".to_string(), vec![material("mp1", &["标签"])])]),
        vec![combo("combo-1", "ENABLED", 1, false)],
        vec![tag("标签")],
    );
    let draw = offline_combo_fixture();
    let text = crate::output::render_draw_offline_combo_json(
        &draw,
        "combo-1",
        424242,
        1_767_225_600,
        1_767_225_600,
        crate::output::CliFormat::Json,
    );
    let parsed: serde_json::Value = serde_json::from_str(&text).expect("合法 json");
    assert_eq!(parsed["source"], "local");
    assert_eq!(parsed["algorithm"], ALGORITHM_COMBO);
    assert_eq!(parsed["comboId"], "combo-1");
    assert_eq!(parsed["fingerprint"], draw.fingerprint);
    assert_eq!(parsed["seed"], 424242);
    // comboSnapshot 为解析后的结构化值：键路径可直达槽位定义
    assert_eq!(parsed["comboSnapshot"]["id"], "combo-1");
    assert_eq!(parsed["comboSnapshot"]["slots"][0]["name"], "主角");
    assert_eq!(parsed["comboSnapshot"]["slots"][0]["count"], 1);
    // items 单组平铺且带 slotName
    assert_eq!(parsed["items"].as_array().unwrap().len(), 1);
    assert_eq!(parsed["items"][0]["id"], "mp1");
    assert_eq!(parsed["items"][0]["slotName"], "主角");
    assert_eq!(parsed["poolSnapshotAt"], "2026-01-01T00:00:00Z");
    assert_eq!(parsed["poolSnapshotAtEpoch"], 1_767_225_600u64);
    assert_eq!(parsed["tagsSnapshotAt"], "2026-01-01T00:00:00Z");
    assert_eq!(parsed["tagsSnapshotAtEpoch"], 1_767_225_600u64);
    assert_eq!(
        parsed["reproduceCommand"],
        "musectl --offline draw --combo combo-1 --seed 424242 --format json"
    );
    assert!(parsed.get("traceId").is_none(), "离线结果无服务端 traceId");
    assert!(parsed.get("purposeId").is_none());
    assert!(parsed.get("appliedPreferences").is_none(), "组合通道不接入偏好链");
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

/// 远程组合结果（render_draw）：组内 item 带 slotName 时 human 词条行追加槽位标注。
#[test]
fn remote_combo_render_annotates_items_with_slot() {
    use muse_core::{DrawGroup, DrawResponse, OutputFormat};
    let mut item = material("mp1", &["标签"]);
    item.slot_name = Some("主角".into());
    let response = DrawResponse {
        id: "d1".into(),
        groups: vec![DrawGroup { index: 1, items: vec![item] }],
        format: OutputFormat::Markdown,
        content: String::new(),
        warnings: Vec::new(),
        created_at: None,
        seed: 424242,
        favorite: false,
        note: None,
        algorithm: ALGORITHM_COMBO.into(),
        catalog_fingerprint: "fp-combo".into(),
        purpose_id: None,
        purpose_snapshot: None,
        applied_preferences: Vec::new(),
        pref_snapshot: None,
        combo_id: Some("combo-1".into()),
        combo_snapshot: None,
    };
    let text = crate::output::render_draw(
        &response,
        crate::output::CliFormat::Human,
        &labels(),
        true,
        &[],
        &[],
    );
    assert!(text.contains("[植物] 样本-mp1【槽位 主角｜植物】"), "组合词条行须带槽位标注");
    assert!(text.contains("算法 java-random-c1"));
    assert!(text.contains("复现命令: musectl draw --combo combo-1"), "复现命令走 --combo");
    assert!(!text.contains("-c "), "组合通道复现命令不得带 -c");

    // legacy 结果（无 slotName）渲染零变化
    let mut legacy_item = material("mp1", &["标签"]);
    legacy_item.slot_name = None;
    let legacy = DrawResponse {
        combo_id: None,
        groups: vec![DrawGroup { index: 1, items: vec![legacy_item] }],
        ..response
    };
    let text = crate::output::render_draw(
        &legacy,
        crate::output::CliFormat::Human,
        &labels(),
        false,
        &[],
        &[],
    );
    assert!(text.contains("[植物] 样本-mp1
"));
    assert!(!text.contains("【槽位"));
}


// ---- 标签筛选通道（S7）：legacy 分类通道 --tags，镜像服务端 V11（MuseService.resolveTagFilterGroups/
//      applyTagFilter）语义；与目的/组合互斥由本地前置校验拒收（exit 2），缓存口径 vs 数据事实分岔 ----

#[test]
fn legacy_tags_reject_purpose_channel() {
    let _guard = env_guard();
    let dir = temp_dir("tags-mx-purpose");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    // 隔离用户级默认缓存（~/.muse/cache 是否存在属机器状态，不属于测试夹具）
    BootstrapCache::save(&bootstrap()).expect("写缓存");
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "-c", "plant", "--tags", "标签", "--purpose", "purpose-1", "--seed", "7",
    ])
    .expect_err("标签与目的同传必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert_eq!(
        error.message,
        "标签筛选与抽卡目的不能同时使用：目的词条组合已定池"
    );
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn combo_tags_reject_mutual_exclusivity() {
    let _guard = env_guard();
    let dir = temp_dir("combo-mx-tags");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    // 隔离用户级默认缓存（~/.muse/cache 是否存在属机器状态，不属于测试夹具）
    BootstrapCache::save(&bootstrap()).expect("写缓存");
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "--combo", "combo-1", "--tags", "标签", "--seed", "7",
    ])
    .expect_err("标签与组合同传必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert_eq!(error.message, "组合通道与标签筛选互斥：槽位 tagFilter 已定池");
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
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "-c", "plant", "--tags", "a,b,c,d,e,f,g,h,i", "--seed", "7",
    ])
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
    fs::write(
        dir.join("bootstrap.json"),
        serde_json::to_string_pretty(&payload).unwrap(),
    )
    .expect("写测试缓存");
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "-c", "plant", "--tags", "标签", "--seed", "7",
    ])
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
        combo: None,
        purpose: None,
        rounds: None,
        seed: None,
        preference: Vec::new(),
        tags: vec!["甲，乙、丙".to_string(), " 丁 ".to_string()],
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
        HashMap::from([(
            "plant".to_string(),
            vec![material("mp1", &["标签"]), material("mp2", &["其他"])],
        )]),
        Vec::new(),
        vec![tag("标签"), tag("其他")],
    );
    // 过滤后仅剩 1 条候选：-r 2 必 PoolTooSmall（无筛选时同参可成功 ⇒ 证明裁剪确实发生在抽样前）
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "-c", "plant", "--tags", "标签", "-r", "2", "--seed", "7",
    ])
    .expect_err("过滤后池不足必须失败");
    assert_eq!(error.exit_code, commands::EXIT_BUSINESS);
    assert!(
        error.message.contains("分类「植物」当前只有 1 个候选词条"),
        " PoolTooSmall 文案：{}",
        error.message
    );
    // 同参不带筛选：池 2 条、-r 2 成功（反向证明上面的失败来自标签裁剪）
    let code = run_offline_draw(&[
        "musectl", "--offline", "draw", "-c", "plant", "-r", "2", "--seed", "7",
    ])
    .expect("无筛选同参必须成功");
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
        HashMap::from([(
            "plant".to_string(),
            vec![material("mp1", &["标签"]), material("mp2", &["其他"])],
        )]),
        Vec::new(),
        vec![tag("标签"), tag("其他")],
    );
    let code = run_offline_draw(&[
        "musectl", "--offline", "draw", "-c", "plant", "--tags", "标签", "-r", "1", "--seed", "424242",
    ])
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
    write_full_cache(
        &dir,
        HashMap::from([("plant".to_string(), vec![material("mp1", &["标签"])])]),
        Vec::new(),
        vec![tag("标签")],
    );
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "-c", "plant", "--tags", "不存在", "--seed", "7",
    ])
    .expect_err("未注册标签必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert_eq!(
        error.message,
        "标签不存在（本地缓存口径）：不存在；如刚新建或重命名标签，请先运行 musectl bootstrap --with-pools 刷新缓存"
    );
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn offline_legacy_tags_disabled_tag_mirrors_server_message_with_exit_four() {
    let _guard = env_guard();
    let dir = temp_dir("tags-disabled-row");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    write_full_cache(
        &dir,
        HashMap::from([("plant".to_string(), vec![material("mp1", &["旧名"])])]),
        Vec::new(),
        vec![tag_status("旧名", "DISABLED")],
    );
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "-c", "plant", "--tags", "旧名", "--seed", "7",
    ])
    .expect_err("停用标签必须失败");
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
    write_full_cache(
        &dir,
        HashMap::from([("plant".to_string(), vec![material("mp1", &["标签"])])]),
        Vec::new(),
        vec![tag("标签")],
    );
    // 抹掉 tags 键，模拟旧缓存（未跑过 S6 起的 --with-pools）
    let path = dir.join("bootstrap.json");
    let mut payload: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    payload.as_object_mut().unwrap().remove("tags");
    fs::write(&path, serde_json::to_string_pretty(&payload).unwrap()).unwrap();
    let error = run_offline_draw(&[
        "musectl", "--offline", "draw", "-c", "plant", "--tags", "标签", "--seed", "7",
    ])
    .expect_err("缺标签快照必须失败");
    assert_eq!(error.exit_code, commands::EXIT_USAGE);
    assert!(error.message.contains("标签快照"), "{}", error.message);
    assert!(error.message.contains("bootstrap --with-pools"));
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}

/// 标签与组合/目的的互斥已在离线用例覆盖；远程通道只需证明合法 --tags 请求不被本地校验误杀
/// （必然到达网络层 ⇒ 指向不可用端口即连接失败 exit 3）。
#[test]
fn remote_legacy_tags_request_passes_validation_and_reaches_network() {
    let _guard = env_guard();
    let dir = temp_dir("tags-remote");
    std::env::set_var("MUSE_CACHE_DIR", &dir);
    BootstrapCache::save(&bootstrap()).expect("写缓存");
    let cli = Cli::parse_from([
        "musectl", "--server", "http://127.0.0.1:1", "--token", "smoke-token",
        "draw", "-c", "plant", "--tags", "标签",
    ]);
    let error = commands::run(cli, MuseConfig::default())
        .expect_err("指向不可用端口必须是连接失败而非用法错误");
    assert_eq!(error.exit_code, commands::EXIT_CONNECTION, "标签请求应到达网络层");
    std::env::remove_var("MUSE_CACHE_DIR");
    let _ = fs::remove_dir_all(&dir);
}
