//! 输出层：human 本地表格渲染 / markdown·text 透传服务端渲染 / json 完整信封 + --explain。

use muse_core::{DrawGroup, DrawResponse, OutputFormat};
use std::collections::HashMap;

/// 输出呈现格式（客户端侧；与服务端 DrawRequest.format 映射见 commands::request_format）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliFormat {
    Human,
    Markdown,
    Json,
    Text,
}

impl CliFormat {
    pub fn parse(value: &str) -> Option<CliFormat> {
        match value {
            "human" => Some(CliFormat::Human),
            "markdown" => Some(CliFormat::Markdown),
            "json" => Some(CliFormat::Json),
            "text" => Some(CliFormat::Text),
            _ => None,
        }
    }
}

/// human 本地渲染（不用于管道；分组标题 + 条目 + 摘要）。
pub fn render_human(groups: &[DrawGroup], labels: &HashMap<String, String>) -> String {
    let mut out = String::new();
    for group in groups {
        out.push_str(&format!("── 组合 {} ──\n", group.index));
        for item in &group.items {
            let label = labels
                .get(&item.category)
                .map(String::as_str)
                .unwrap_or(item.category.as_str());
            out.push_str(&format!("[{}] {}\n", label, item.name));
            if !item.summary.is_empty() {
                out.push_str(&format!("{}\n", item.summary));
            }
            if !item.tags.is_empty() {
                out.push_str(&format!("标签：{}\n", item.tags.join("、")));
            }
        }
        out.push('\n');
    }
    out
}

/// draw 输出组装。trace_id 仅 json 信封使用。
pub fn render_draw(
    response: &DrawResponse,
    format: CliFormat,
    labels: &HashMap<String, String>,
    explain: bool,
) -> String {
    let mut out = match format {
        CliFormat::Human => {
            let body = render_human(&response.groups, labels);
            format!("抽卡结果（种子 {}，算法 {}）\n{}", response.seed, response.algorithm, body)
        }
        // markdown/text：服务端渲染文本逐字节透传（与服务端/UI 复制内容一致）
        CliFormat::Markdown | CliFormat::Text => response.content.clone(),
        CliFormat::Json => serde_json::to_string_pretty(&response).unwrap_or_default(),
    };
    for warning in &response.warnings {
        out.push_str(&format!("\n提示：{warning}"));
    }
    if explain {
        out.push_str(&format!(
            "\n── 复现信息 ──\ncatalogFingerprint: {}\n种子: {}\n算法: {}\n",
            response.catalog_fingerprint, response.seed, response.algorithm
        ));
    }
    out
}

/// json 输出（完整信封，含 traceId）：CLI 管道友好形态。
pub fn render_envelope(data: &DrawResponse, trace_id: Option<&str>) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "code": 0,
        "message": "ok",
        "data": data,
        "traceId": trace_id,
    }))
    .unwrap_or_default()
}

/// 服务端渲染格式（请求 format 字段；human 映射 markdown——服务端无 human，文本源取 markdown）。
pub fn request_format(format: CliFormat) -> OutputFormat {
    match format {
        CliFormat::Human | CliFormat::Markdown => OutputFormat::Markdown,
        CliFormat::Text => OutputFormat::Text,
        CliFormat::Json => OutputFormat::Json,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use muse_core::Material;

    fn group() -> DrawGroup {
        DrawGroup {
            index: 1,
            items: vec![Material {
                id: "m1".into(),
                category: "fictional-character".into(),
                name: "宋拾遗".into(),
                summary: "游侠".into(),
                source: "builtin".into(),
                source_url: None,
                tags: vec!["江湖".into()],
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
            }],
        }
    }

    fn labels() -> HashMap<String, String> {
        HashMap::from([("fictional-character".to_string(), "虚构人物".to_string())])
    }

    #[test]
    fn human_render_uses_labels_and_marks_groups() {
        let text = render_human(&[group()], &labels());
        assert!(text.contains("── 组合 1 ──"));
        assert!(text.contains("[虚构人物] 宋拾遗"));
        assert!(text.contains("标签：江湖"));
    }

    #[test]
    fn markdown_and_text_pass_through_server_content() {
        let response = DrawResponse {
            id: "d1".into(),
            groups: vec![group()],
            format: OutputFormat::Markdown,
            content: "# 服务端渲染".into(),
            warnings: Vec::new(),
            created_at: None,
            seed: 42,
            favorite: false,
            note: None,
            algorithm: "java-random-v1".into(),
            catalog_fingerprint: "fp".into(),
            purpose_id: None,
            purpose_snapshot: None,
            applied_preferences: Vec::new(),
            pref_snapshot: None,
            combo_id: None,
            combo_snapshot: None,
        };
        assert_eq!(render_draw(&response, CliFormat::Markdown, &labels(), false), "# 服务端渲染");
        assert_eq!(render_draw(&response, CliFormat::Text, &labels(), false), "# 服务端渲染");
    }

    #[test]
    fn explain_appends_fingerprint_seed_and_algorithm() {
        let response = DrawResponse {
            id: "d1".into(),
            groups: Vec::new(),
            format: OutputFormat::Text,
            content: String::new(),
            warnings: vec!["提示A".into()],
            created_at: None,
            seed: 7,
            favorite: false,
            note: None,
            algorithm: "java-random-v1".into(),
            catalog_fingerprint: "fp-1".into(),
            purpose_id: None,
            purpose_snapshot: None,
            applied_preferences: Vec::new(),
            pref_snapshot: None,
            combo_id: None,
            combo_snapshot: None,
        };
        let text = render_draw(&response, CliFormat::Human, &labels(), true);
        assert!(text.contains("catalogFingerprint: fp-1"));
        assert!(text.contains("种子: 7"));
        assert!(text.contains("提示：提示A"));
    }

    #[test]
    fn request_format_maps_human_to_markdown() {
        assert_eq!(request_format(CliFormat::Human), OutputFormat::Markdown);
        assert_eq!(request_format(CliFormat::Json), OutputFormat::Json);
        assert_eq!(request_format(CliFormat::Text), OutputFormat::Text);
    }
}