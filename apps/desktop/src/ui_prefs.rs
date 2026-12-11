//! 词条偏好域（V9）：归属目的/分类下拉刷新、偏好列表装载、启用切换、删除、页内表单保存。
//! 2026-12-07 自 ui.rs 拆出（规则 22：单文件 ≤800 行）；ui.rs 经 use 引用，原位置留指针。

use std::rc::Rc;

use gtk::prelude::*;

use crate::run_bg;
use crate::ui::Ui;
use crate::ui_shell::client;
// P2-4 修正（2026-12-09 第六批）：偏好归属下拉原把 label 渲染成「工程名 / 目的名」，
// 违反需求 CON-06「页面不重复右上角已选工程名」与原型 P-1 / W-02「工程名只出现在顶栏，
// P1 页面无工程名重复」（原型判定框为 □，即当时未通过）。
// 现改为：**只列当前工程的目的**，label 为**纯目的名**——当前工程已在顶栏常驻显示，
// 页面内不必重复；且 2026-12-06 已移除工程切换器，用户本就无法切到其他工程，
// 列出其他工程的目的属于「工程切换器时代」的遗留无用选项。
// 偏好列表侧则补上**归属目的名**（不是工程名）：补足「这条偏好挂在哪个目的下」的信息，
// 同时不重复顶栏工程名。

/// 偏好归属目的下拉的选项（id, label）。
///
/// 口径（P2-4）：
///   - 首项是全局哨兵 `*`（「全局（跨目的）」），对应 purpose_id='*' 的跨目的偏好；
///   - 其余只列**当前工程**的目的，label 为**纯目的名**（不含工程名）——
///     工程名只在顶栏出现（CON-06 / 原型 P-1 / W-02）；
///   - 无当前工程时只剩全局哨兵（抽卡必有工程，无工程语境下无法挂靠具体目的）。
pub(crate) fn purpose_rows(current_project_id: Option<&str>, purposes: &[muse_core::Purpose]) -> Vec<(String, String)> {
    let mut rows = vec![("*".to_string(), "全局（跨目的）".to_string())];
    let Some(project_id) = current_project_id else {
        return rows;
    };
    rows.extend(
        purposes
            .iter()
            .filter(|purpose| purpose.project_id.as_deref() == Some(project_id))
            .map(|purpose| (purpose.id.clone(), purpose.name.clone())),
    );
    rows
}

/// 偏好归属目的下拉：全局哨兵 * + **当前工程**的目的（label 为纯目的名，不含工程名）。
pub(crate) fn refresh_pref_purposes(ui: &Rc<Ui>) {
    let current_project = ui.active_project.borrow().as_ref().map(|(id, _)| id.clone());
    let rows: Vec<(String, String)> = client(ui)
        .ok()
        .and_then(|client| client.purposes().ok())
        .map(|purposes| purpose_rows(current_project.as_deref(), &purposes))
        .unwrap_or_else(|| purpose_rows(current_project.as_deref(), &[]));
    let labels: Vec<&str> = rows.iter().map(|(_, name)| name.as_str()).collect();
    ui.pref_purpose.set_model(Some(&gtk::StringList::new(&labels)));
    *ui.pref_purpose_ids.borrow_mut() = rows;
}
/// 偏好作用分类下拉：来自 bootstrap 的目录（表单打开时刷新）。
pub(crate) fn refresh_pref_categories(ui: &Rc<Ui>) {
    let catalog = ui.catalog.borrow();
    let labels: Vec<String> = catalog.iter().map(|category| category.label.clone()).collect();
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    ui.pref_category.set_model(Some(&gtk::StringList::new(&refs)));
    *ui.pref_category_ids.borrow_mut() = catalog.iter().map(|category| category.id.clone()).collect();
}

/// 偏好归属目的的显示名：全局哨兵 `*` → 「全局」；其余按 purpose_id 查目的名。
/// 查不到时回退为「未知目的」而不是静默留空（让人知道归属信息缺失，而不是以为无归属）。
fn purpose_display_name(ui: &Rc<Ui>, purpose_id: &str) -> String {
    if purpose_id == "*" {
        return "全局".to_string();
    }
    ui.purposes_cache
        .borrow()
        .iter()
        .find(|purpose| purpose.id == purpose_id)
        .map(|purpose| purpose.name.clone())
        .unwrap_or_else(|| "未知目的".to_string())
}
/// 加载偏好表单勾选词条：按当前所选分类（每次展开/切换分类刷新）。
pub(crate) fn load_pref_terms(ui: &Rc<Ui>) {
    while let Some(child) = ui.pref_terms.first_child() {
        ui.pref_terms.remove(&child);
    }
    let index = ui.pref_category.selected() as usize;
    let Some(category) = ui.pref_category_ids.borrow().get(index).cloned() else {
        ui.pref_status.set_text("请先连接服务加载分类。");
        return;
    };
    let Some(client) = client(ui).ok() else {
        ui.pref_status.set_text("请先连接服务。");
        return;
    };
    let max_size = ui.limits.borrow().page_size_max.max(1);
    let category_label = category.clone();
    // 仅列启用词条（V12）：停用词条不再作为偏好白名单候选；size 取服务端每页上限，一页覆盖整个分类。
    run_bg(move || client.materials_page(Some(&category), None, Some("ENABLED"), "recent", 1, max_size), {
        let ui = ui.clone();
        move |rows: Result<muse_core::MaterialPage, _>| match rows {
            Ok(page) => {
                let total = page.items.len();
                for item in page.items {
                    let check = gtk::CheckButton::with_label(&format!("{} · {}", category_label, item.name));
                    check.set_widget_name(&item.id);
                    ui.pref_terms.append(&check);
                }
                ui.pref_status.set_text(&format!("共 {total} 个候选项；勾选词条与标签规则可并存（取并集）。"));
            }
            Err(error) => ui.pref_status.set_text(&format!("词条加载失败：{error}")),
        }
    });
}

/// 从服务端装载偏好列表：每行启用开关 + 删除按钮，行名携带模式与范围。
pub(crate) fn load_preferences(ui: &Rc<Ui>) {
    while let Some(child) = ui.pref_list.first_child() {
        ui.pref_list.remove(&child);
    }
    ui.preferences.borrow_mut().clear();
    let Some(client) = client(ui).ok() else {
        return;
    };
    run_bg(move || client.preferences(None), {
        let ui = ui.clone();
        move |result: Result<Vec<muse_core::Preference>, _>| match result {
            Ok(preferences) => {
                let empty = preferences.is_empty();
                let active = preferences.iter().filter(|item| item.enabled).count();
                ui.pref_summary_label.set_text(&if empty {
                    "高级筛选 · 词条偏好（未配置）".to_string()
                } else {
                    format!("高级筛选 · 词条偏好（{active} 条生效 / 共 {} 条）", preferences.len())
                });
                for preference in preferences {
                    let mode_name = match preference.mode.as_str() {
                        "whitelist" => "白名单",
                        "exclude" => "排除",
                        "weight" => "权重",
                        _ => preference.mode.as_str(),
                    };
                    let scope_name = if preference.scope == "global" {
                        "全局".to_string()
                    } else {
                        format!("分类·{}", preference.category.clone().unwrap_or_default())
                    };
                    let enabled = preference.enabled;
                    // 归属目的名（P2-4）：补足「这条偏好挂在哪个目的下」的信息——
                    // 用**目的名**而非工程名，既不重复顶栏工程名（CON-06），又让归属可辨。
                    let purpose_name = purpose_display_name(&ui, preference.purpose_id.as_str());
                    let check =
                        gtk::CheckButton::with_label(&format!("{}（{}·{}·{}）", preference.name, mode_name, scope_name, purpose_name));
                    check.set_active(enabled);
                    check.set_widget_name(&preference.id);
                    check.set_tooltip_text(Some(if enabled { "已启用；点击停用" } else { "已停用；点击启用" }));
                    {
                        let ui = ui.clone();
                        check.connect_toggled(move |toggled| toggle_preference(&ui, toggled));
                    }
                    let delete = gtk::Button::with_label("删");
                    delete.add_css_class("tool-btn");
                    delete.set_tooltip_text(Some("删除该偏好（两步确认）"));
                    delete.set_widget_name(&preference.id);
                    {
                        let ui = ui.clone();
                        delete.connect_clicked(move |button| delete_preference(&ui, button));
                    }
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
                    check.set_hexpand(true);
                    row.append(&check);
                    row.append(&delete);
                    ui.pref_list.append(&row);
                    ui.preferences.borrow_mut().push(preference);
                }
                if empty {
                    let hint = gtk::Label::new(Some("暂无偏好；点「＋ 偏好」创建白名单 / 排除 / 权重规则。"));
                    hint.add_css_class("dim-label");
                    hint.set_wrap(true);
                    ui.pref_list.append(&hint);
                }
            }
            Err(error) => ui.pref_status.set_text(&format!("偏好加载失败：{error}")),
        }
    });
}

/// 用当前行数据重建完整输入（整体替换语义），仅翻转 enabled；其余字段保持不变。
pub(crate) fn preference_input_from(row: &muse_core::Preference, enabled: bool) -> muse_core::PreferenceInput {
    muse_core::PreferenceInput {
        purpose_id: row.purpose_id.clone(),
        name: row.name.clone(),
        scope: row.scope.clone(),
        category: row.category.clone(),
        mode: row.mode.clone(),
        selector: row.selector.clone(),
        params: row.params.clone(),
        enabled,
        priority: row.priority,
        note: row.note.clone(),
    }
}

pub(crate) fn toggle_preference(ui: &Rc<Ui>, check: &gtk::CheckButton) {
    let id = check.widget_name().to_string();
    let enabled = check.is_active();
    let row = ui.preferences.borrow().iter().find(|row| row.id == id).cloned();
    let Some(row) = row else {
        return;
    };
    let Some(client) = client(ui).ok() else {
        ui.pref_status.set_text("请先连接服务。");
        return;
    };
    let input = preference_input_from(&row, enabled);
    run_bg(move || client.update_preference(&id, &input), {
        let ui = ui.clone();
        let name = row.name.clone();
        move |result: Result<muse_core::Preference, _>| match result {
            Ok(updated) => {
                ui.pref_status.set_text(&format!("偏好「{}」已{}。", updated.name, if updated.enabled { "启用" } else { "停用" }))
            }
            Err(error) => {
                ui.pref_status.set_text(&format!("切换失败：{error}"));
                load_preferences(&ui); // 失败即回读真实状态，避免界面与服务端漂移
                let _ = name;
            }
        }
    });
}

pub(crate) fn delete_preference(ui: &Rc<Ui>, button: &gtk::Button) {
    let id = button.widget_name().to_string();
    let Some(client) = client(ui).ok() else {
        ui.pref_status.set_text("请先连接服务。");
        return;
    };
    run_bg(move || client.delete_preference(&id), {
        let ui = ui.clone();
        move |result: Result<muse_core::DeleteResponse, _>| match result {
            Ok(_) => {
                ui.pref_status.set_text("偏好已删除。");
                load_preferences(&ui);
            }
            Err(error) => ui.pref_status.set_text(&format!("删除失败：{error}")),
        }
    });
}

/// 保存偏好：收集表单 → PreferenceInput → 服务端校验落库；错误信息直接显示在表单状态行。
pub(crate) fn save_preference(ui: &Rc<Ui>) {
    let name = ui.pref_name.text().trim().to_string();
    if name.is_empty() {
        ui.pref_status.set_text("偏好名称不能为空。");
        return;
    }
    let index = ui.pref_purpose.selected() as usize;
    let Some((purpose_id, _)) = ui.pref_purpose_ids.borrow().get(index).cloned() else {
        ui.pref_status.set_text("请选择偏好归属目的（或全局）。");
        return;
    };
    let global = ui.pref_scope.selected() == 1;
    let category = if global { None } else { ui.pref_category_ids.borrow().get(ui.pref_category.selected() as usize).cloned() };
    if !global && category.is_none() {
        ui.pref_status.set_text("分类内偏好必须选择分类；请先连接服务。");
        return;
    }
    let mode = ["whitelist", "exclude", "weight"][ui.pref_mode.selected().min(2) as usize];
    let mut entry_ids = Vec::new();
    let mut child = ui.pref_terms.first_child();
    while let Some(widget) = child {
        if let Ok(check) = widget.clone().downcast::<gtk::CheckButton>() {
            if check.is_active() {
                entry_ids.push(check.widget_name().to_string());
            }
        }
        child = widget.next_sibling();
    }
    let split_tags =
        |text: &str| -> Vec<String> { text.split([',', '，']).map(|tag| tag.trim().to_string()).filter(|tag| !tag.is_empty()).collect() };
    let include = split_tags(ui.pref_tags_include.text().as_str());
    let exclude = split_tags(ui.pref_tags_exclude.text().as_str());
    if entry_ids.is_empty() && include.is_empty() && exclude.is_empty() {
        ui.pref_status.set_text("选择器不能为空：请勾选词条或填写标签规则。");
        return;
    }
    // Both limits come from the server (preference.selector.max.entries): the server checks the selected material
    // ids against it AND the tag rules (include + exclude) against it separately. Checking both here means the user is
    // told before the request instead of after the server rejects the preference.
    let selector_max = ui.limits.borrow().preference_selector_max_entries;
    if entry_ids.len() > selector_max as usize {
        ui.pref_status.set_text(&format!("勾选词条最多 {selector_max} 个（当前 {} 个）：请减少勾选后再保存。", entry_ids.len()));
        return;
    }
    let tag_rule_count = include.len() + exclude.len();
    if tag_rule_count > selector_max as usize {
        ui.pref_status
            .set_text(&format!("标签规则最多 {selector_max} 个（当前 {tag_rule_count} 个，含包含与排除）：请减少标签规则后再保存。"));
        return;
    }
    let parse_weight = |text: &str| -> Result<Option<f64>, String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        trimmed.parse::<f64>().map(Some).map_err(|_| format!("倍率必须是数字：{trimmed}"))
    };
    let params = if mode == "weight" {
        let boost = match parse_weight(ui.pref_boost.text().as_str()) {
            Ok(value) => value,
            Err(error) => {
                ui.pref_status.set_text(&error);
                return;
            }
        };
        let decay = match parse_weight(ui.pref_decay.text().as_str()) {
            Ok(value) => value,
            Err(error) => {
                ui.pref_status.set_text(&error);
                return;
            }
        };
        let cap = match parse_weight(ui.pref_cap.text().as_str()) {
            Ok(value) => value,
            Err(error) => {
                ui.pref_status.set_text(&error);
                return;
            }
        };
        muse_core::PreferenceParams { strict: None, combine: None, boost, decay, cap }
    } else {
        muse_core::PreferenceParams { strict: Some(ui.pref_strict.is_active()), combine: None, boost: None, decay: None, cap: None }
    };
    let selector = muse_core::PreferenceSelector {
        entry_ids,
        tag_rule: if include.is_empty() && exclude.is_empty() { None } else { Some(muse_core::PreferenceTagRule { include, exclude }) },
    };
    let Some(client) = client(ui).ok() else {
        ui.pref_status.set_text("请先连接服务。");
        return;
    };
    let input = muse_core::PreferenceInput {
        purpose_id,
        name,
        scope: if global { "global".into() } else { "category".into() },
        category,
        mode: mode.to_string(),
        selector,
        params,
        enabled: true,
        priority: 0,
        note: None,
    };
    ui.pref_status.set_text("正在保存偏好…");
    run_bg(move || client.create_preference(&input), {
        let ui = ui.clone();
        move |result: Result<muse_core::Preference, _>| match result {
            Ok(preference) => {
                ui.pref_status.set_text(&format!("偏好「{}」已保存并启用。", preference.name));
                ui.pref_name.set_text("");
                load_preferences(&ui);
            }
            Err(error) => ui.pref_status.set_text(&format!("保存失败：{error}")),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::purpose_rows;

    fn purpose(id: &str, project_id: Option<&str>, name: &str) -> muse_core::Purpose {
        muse_core::Purpose {
            id: id.into(),
            project_id: project_id.map(str::to_string),
            name: name.into(),
            description: None,
            enabled: true,
            term_ids: Vec::new(),
            created_at: None,
            updated_at: None,
        }
    }

    /// 正例：只列当前工程的目的，且 label 为**纯目的名**（不含工程名）——
    /// 工程名只出现在顶栏（CON-06 / 原型 P-1 / W-02）。
    #[test]
    fn purpose_rows_lists_only_current_project_without_project_name() {
        let purposes = vec![
            purpose("p1", Some("proj-a"), "战斗"),
            purpose("p2", Some("proj-a"), "日常"),
            purpose("p3", Some("proj-b"), "别的工程的目的"),
        ];
        let rows = purpose_rows(Some("proj-a"), &purposes);
        assert_eq!(rows.len(), 3, "全局哨兵 + 当前工程 2 个目的");
        assert_eq!(rows[0], ("*".to_string(), "全局（跨目的）".to_string()));
        assert_eq!(rows[1], ("p1".to_string(), "战斗".to_string()));
        assert_eq!(rows[2], ("p2".to_string(), "日常".to_string()));
        for (_, label) in &rows {
            assert!(!label.contains('/'), "label 不得含工程名分隔符：{label}");
            assert!(!label.contains("别的工程"), "不得出现其他工程的目的：{label}");
        }
    }

    /// 反例：无当前工程时只剩全局哨兵（抽卡必有工程，无语境不挂靠具体目的）。
    #[test]
    fn purpose_rows_without_current_project_only_has_global_sentinel() {
        let purposes = vec![purpose("p1", Some("proj-a"), "战斗")];
        let rows = purpose_rows(None, &purposes);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "*");
    }

    /// 反例：当前工程下没有目的时也只留全局哨兵（不留空白让人猜）。
    #[test]
    fn purpose_rows_with_no_purposes_keeps_only_sentinel() {
        let rows = purpose_rows(Some("proj-a"), &[]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "*");
    }
}

#[cfg(test)]
mod selector_limit_tests {
    /// 服务端口径（MusePreferenceAdmin）：勾选词条数 <= 上限；标签规则数（包含 + 排除）<= 上限。
    /// 客户端必须与服务端逐项一致，否则用户只在提交后才知道被拒。
    fn limits_ok(entry_count: usize, tag_rule_count: usize, max: usize) -> bool {
        entry_count <= max && tag_rule_count <= max
    }

    /// 正例：两项都在上限内。
    #[test]
    fn selector_limits_accept_values_within_the_cap() {
        assert!(limits_ok(3, 2, 200));
        assert!(limits_ok(0, 0, 200));
    }

    /// 反例：词条超量（服务端报「单条偏好最多关联 N 个词条」）。
    #[test]
    fn selector_limits_reject_too_many_entries() {
        assert!(!limits_ok(201, 0, 200));
    }

    /// 反例：标签规则总数超量（服务端报「标签规则最多 N 个标签」），与词条数分开计算。
    #[test]
    fn selector_limits_reject_too_many_tag_rules() {
        assert!(!limits_ok(0, 201, 200));
        assert!(limits_ok(10, 191, 200));
    }

    /// 边界：标签规则与词条数**分别**对上限计数（两项互不影响）。
    #[test]
    fn selector_limits_count_entries_and_tag_rules_separately() {
        assert!(limits_ok(200, 200, 200));
        assert!(limits_ok(10, 191, 200));
    }

    /// 边界：恰好等于上限时通过（与服务端 `> max` 的判定一致）。
    #[test]
    fn selector_limits_accept_exactly_the_cap() {
        assert!(limits_ok(200, 200, 200));
        assert!(!limits_ok(201, 0, 200));
    }
}
