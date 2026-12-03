use muse_core::{render, validate_draw, DrawGroup, Material, OutputFormat};
use std::collections::HashMap;

fn material(category: &str, name: &str) -> Material {
    Material {
        id: name.into(),
        category: category.into(),
        name: name.into(),
        summary: "一段可用于创作的素材描述".into(),
        source: "builtin".into(),
        source_url: None,
        tags: vec!["灵感".into()],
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
        updated_at: None,
    }
}

#[test]
fn validates_multi_category_draw_and_rejects_duplicates() {
    assert!(validate_draw(&["character".into(), "weapon".into()], 4, 8, 20).is_ok());
    assert!(validate_draw(&[], 1, 8, 20).is_err());
    assert!(validate_draw(&["character".into(), "character".into()], 1, 8, 20).is_err());
    assert!(validate_draw(&["character".into()], 0, 8, 20).is_err());
    assert!(validate_draw(&["character".into()], 21, 8, 20).is_err());
    assert!(
        validate_draw(&["character".into()], 6, 8, 5).is_err(),
        "轮数上限来自 bootstrap 配置"
    );
    assert!(
        validate_draw(&["a".into(), "b".into(), "c".into()], 1, 2, 20).is_err(),
        "分类数上限来自 bootstrap 配置"
    );
    assert!(
        validate_draw(&["unknown".into()], 1, 8, 20).is_ok(),
        "分类合法性由服务端校验，客户端不再持有白名单"
    );
}

#[test]
fn renders_markdown_json_and_plain_text_without_losing_materials() {
    let mut labels = HashMap::new();
    labels.insert("character".to_string(), "虚构人物".to_string());
    labels.insert("weapon".to_string(), "武器".to_string());
    let groups = vec![DrawGroup {
        index: 1,
        items: vec![
            material("character", "失忆的星图师"),
            material("weapon", "折叠光刃"),
        ],
    }];
    let markdown = render(&groups, OutputFormat::Markdown, &labels).unwrap();
    assert!(markdown.contains("# 灵感组合 1"));
    assert!(markdown.contains("## 虚构人物"));
    assert!(markdown.contains("失忆的星图师"));
    assert!(markdown.contains("一段可用于创作的素材描述"));
    let json = render(&groups, OutputFormat::Json, &labels).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed["groups"][0]["items"].as_array().unwrap().len(), 2);
    let text = render(&groups, OutputFormat::Text, &labels).unwrap();
    assert!(text.contains("灵感组合 1"));
    assert!(text.contains("[武器] 折叠光刃"));
    // 未知分类回退为 ID 本身，不 panic
    let fallback = render(&groups, OutputFormat::Markdown, &HashMap::new()).unwrap();
    assert!(fallback.contains("## character"));
}
