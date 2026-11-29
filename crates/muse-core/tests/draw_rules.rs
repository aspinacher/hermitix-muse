use muse_core::{render, validate_draw, DrawGroup, Material, OutputFormat};

fn material(category: &str, name: &str) -> Material {
    Material {
        id: name.into(), category: category.into(), name: name.into(),
        summary: "一段可用于创作的素材描述".into(), source: "builtin".into(),
        source_url: None, tags: vec!["灵感".into()],
        owner_user_id: None, created_at: None, updated_at: None,
    }
}

#[test]
fn validates_multi_category_draw_and_rejects_duplicates() {
    assert!(validate_draw(&["character".into(), "weapon".into()], 4).is_ok());
    assert!(validate_draw(&[], 1).is_err());
    assert!(validate_draw(&["character".into(), "character".into()], 1).is_err());
    assert!(validate_draw(&["character".into()], 0).is_err());
    assert!(validate_draw(&["character".into()], 21).is_err());
    assert!(validate_draw(&["unknown".into()], 1).is_err());
}

#[test]
fn renders_markdown_json_and_plain_text_without_losing_materials() {
    let groups = vec![DrawGroup { index: 1, items: vec![
        material("character", "失忆的星图师"), material("weapon", "折叠光刃"),
    ]}];
    let markdown = render(&groups, OutputFormat::Markdown).unwrap();
    assert!(markdown.contains("# 灵感组合 1"));
    assert!(markdown.contains("失忆的星图师"));
    assert!(markdown.contains("一段可用于创作的素材描述"));
    let json = render(&groups, OutputFormat::Json).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed["groups"][0]["items"].as_array().unwrap().len(), 2);
    let text = render(&groups, OutputFormat::Text).unwrap();
    assert!(text.contains("灵感组合 1"));
    assert!(text.contains("折叠光刃"));
}
