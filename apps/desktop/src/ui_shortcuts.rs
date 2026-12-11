//! 键盘快捷键与无障碍标签域（桌面端）：
//!
//! 目标（调研建议：GTK4 HIG accessibility）：让核心操作**不依赖鼠标**即可完成，
//! 并让屏幕阅读器能读出控件用途。
//!
//! 设计要点：**单一动作表**（[`ShortcutSpec`]）同时驱动两件事——注册快捷键、给控件注入无障碍描述。
//! 这样「快捷键提示」与「实际绑定的键」永不失配（两处各写一份必然漂移）。
//!
//! 选键原则：用 `Ctrl+Alt+…` 而非 `Ctrl+…`：Ctrl 组合要留给文本框的复制/粘贴/撤销等原生语义，
//! Alt 组合在桌面端几乎无冲突，且在 GTK 里不与输入法/窗口管理器抢占。

use gtk::prelude::*;
use gtk::{ShortcutAction, ShortcutController, ShortcutTrigger};

use crate::ui::Ui;
use crate::ui_draw::{copy_text, draw_cards_with_seed, draw_random, export_output, refresh_favorite_button, toggle_favorite};
use crate::ui_shell::show_page;

/// 一个全局快捷键动作（单一真源：注册 + 无障碍提示共用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ShortcutSpec {
    /// 动作标识（供单测断言与日志引用）。
    pub(crate) id: &'static str,
    /// GTK 快捷键触发串（如 `<Control><Alt>d`）。
    pub(crate) trigger: &'static str,
    /// 人类可读的动作说明（进 tooltip 与无障碍描述）。
    pub(crate) label: &'static str,
}

/// 全局快捷键动作表（顺序即帮助面板展示顺序）。
pub(crate) const SHORTCUTS: &[ShortcutSpec] = &[
    ShortcutSpec { id: "draw-random", trigger: "<Control><Alt>d", label: "随机抽卡（按服务端默认轮数）" },
    ShortcutSpec { id: "draw-seed", trigger: "<Control><Alt>s", label: "按种子抽卡（可复现）" },
    ShortcutSpec { id: "favorite", trigger: "<Control><Alt>f", label: "收藏 / 取消收藏当前结果" },
    ShortcutSpec { id: "copy", trigger: "<Control><Alt>c", label: "复制当前结果内容" },
    ShortcutSpec { id: "export", trigger: "<Control><Alt>e", label: "把当前结果导出为文件" },
    ShortcutSpec { id: "page-draw", trigger: "<Control><Alt>1", label: "切换到抽卡页" },
    ShortcutSpec { id: "page-manage", trigger: "<Control><Alt>2", label: "切换到词条管理页" },
    ShortcutSpec { id: "page-settings", trigger: "<Control><Alt>3", label: "切换到设置页" },
];

/// 按动作 id 取快捷键规格。
pub(crate) fn spec(id: &str) -> Option<&'static ShortcutSpec> {
    SHORTCUTS.iter().find(|item| item.id == id)
}

/// 给控件设置**可访问名称**（屏幕阅读器读出的用途名），不涉及快捷键。
///
/// 与 `describe` 的区别：`describe` 绑定的是「全局快捷键动作」，名称与按键提示必须同源；
/// 而输入框、下拉、只读文本区等控件**没有快捷键**，其用途名是另一件事 —— 用本函数单独设置，
/// 避免把「控件叫什么」和「按什么键」耦合，也避免为一个输入框硬造一个快捷键动作。
pub(crate) fn accessible_name<W: IsA<gtk::Widget> + IsA<gtk::Accessible>>(widget: &W, name: &str) {
    widget.update_property(&[gtk::accessible::Property::Label(name)]);
}

/// 给控件注入无障碍描述（屏幕阅读器可读出用途），并把快捷键补进 tooltip。
///
/// 幂等：重复调用会以最新描述覆盖（tooltip 已含快捷键时不重复追加）。
pub(crate) fn describe<W: IsA<gtk::Widget> + IsA<gtk::Accessible>>(widget: &W, id: &str) {
    let Some(spec) = spec(id) else { return };
    let shortcut = human_trigger(spec.trigger);
    let description = format!("{}（快捷键：{}）", spec.label, shortcut);
    widget.update_property(&[gtk::accessible::Property::Label(spec.label), gtk::accessible::Property::Description(&description)]);
    let tooltip = match widget.tooltip_text() {
        Some(existing) if !existing.trim().is_empty() => {
            if existing.contains(&shortcut) {
                existing.to_string()
            } else {
                format!("{existing}（快捷键：{shortcut}）")
            }
        }
        _ => description,
    };
    widget.set_tooltip_text(Some(&tooltip));
}

/// GTK 触发串转人类可读形式：`<Control><Alt>d` → `Ctrl+Alt+D`。
pub(crate) fn human_trigger(trigger: &str) -> String {
    let mut parts = Vec::new();
    let mut key = String::new();
    let mut chars = trigger.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '<' => {
                let mut name = String::new();
                for next in chars.by_ref() {
                    if next == '>' {
                        break;
                    }
                    name.push(next);
                }
                match name.as_str() {
                    "Control" | "Ctrl" => parts.push("Ctrl".to_string()),
                    "Alt" => parts.push("Alt".to_string()),
                    "Shift" => parts.push("Shift".to_string()),
                    other => parts.push(other.to_string()),
                }
            }
            _ => key.push(ch),
        }
    }
    if !key.is_empty() {
        parts.push(key.to_uppercase());
    }
    parts.join("+")
}

/// 注册全部全局快捷键（幂等：同一 trigger 只注册一次）。
///
/// 实现路径（GTK4 标准做法）：`gio::SimpleAction` 挂到窗口的 `ActionGroup`，
/// `gtk::Shortcut` 用 `ShortcutAction::parse_string("win.<动作名>")` 指向该 action。
/// （`gtk::ShortcutAction` 本身**没有** activate 信号——它是被 GTK 调用的目标，
///   真正要连信号的是 `gio::SimpleAction`。）
///
/// 作用域：`ShortcutScope::Global`（窗口失焦也生效）——自动化/批处理场景常用。
pub(crate) fn register(ui: &Ui) {
    let controller = ShortcutController::new();
    controller.set_scope(gtk::ShortcutScope::Global);
    let group = gtk::gio::SimpleActionGroup::new();
    for spec in SHORTCUTS {
        let Some(trigger) = ShortcutTrigger::parse_string(spec.trigger) else { continue };
        let action = gtk::gio::SimpleAction::new(spec.id, None);
        let ui = ui.clone();
        let id = spec.id;
        action.connect_activate(move |_, _| run_action(&ui, id));
        group.add_action(&action);
        // ShortcutAction 用「<action-group 名>.<action 名>」定位；窗口默认 action group 名为 "win"。
        let Some(shortcut_action) = ShortcutAction::parse_string(&format!("win.{}", spec.id)) else { continue };
        let shortcut = gtk::Shortcut::new(Some(trigger), Some(shortcut_action));
        controller.add_shortcut(shortcut);
    }
    // 窗口须安装 action group（否则 GTK 找不到 "win.xxx" 目标），并把 controller 挂住保活。
    ui.window.insert_action_group("win", Some(&group));
    unsafe {
        ui.window.set_data("muse-shortcut-controller", controller);
    }
}

/// 快捷键动作分发（id 与 [`SHORTCUTS`] 一一对应；未知名忽略）。
fn run_action(ui: &Ui, id: &str) {
    match id {
        "draw-random" => draw_random(ui),
        "draw-seed" => draw_cards_with_seed(ui, None, false),
        "favorite" => {
            refresh_favorite_button(ui);
            toggle_favorite(ui);
        }
        "copy" => copy_text(ui, &current_text(ui), "已复制当前结果"),
        "export" => export_output(ui),
        "page-draw" => show_page(ui, "draw"),
        "page-manage" => show_page(ui, "manage"),
        "page-settings" => show_page(ui, "settings"),
        _ => {}
    }
}

/// 当前结果文本（复制快捷键用）：与「复制」按钮同源（格式化输出 TextView 的全文）。
fn current_text(ui: &Ui) -> String {
    ui.output.buffer().text(&ui.output.buffer().start_iter(), &ui.output.buffer().end_iter(), false).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_table_has_unique_ids_and_triggers() {
        let mut ids: Vec<&str> = SHORTCUTS.iter().map(|item| item.id).collect();
        ids.sort_unstable();
        let unique = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), unique, "动作 id 不得重复：{ids:?}");
        let mut triggers: Vec<&str> = SHORTCUTS.iter().map(|item| item.trigger).collect();
        triggers.sort_unstable();
        let unique = triggers.len();
        triggers.dedup();
        assert_eq!(triggers.len(), unique, "快捷键不得重复：{triggers:?}");
    }

    #[test]
    fn every_shortcut_trigger_parses_and_has_label() {
        // GTK 解析器需已初始化（parse_string 内有 assert_initialized_main_thread!）。
        // 无显示环境时 gtk::init() 仍会成功（不要求 X11 连接，解析器是纯数据层）。
        let _ = gtk::init();
        for entry in SHORTCUTS {
            assert!(ShortcutTrigger::parse_string(entry.trigger).is_some(), "触发串必须被 GTK 接受：{}", entry.trigger);
            assert!(!entry.label.trim().is_empty(), "动作必须有可读说明：{}", entry.id);
        }
    }

    /// 触发串 → 人类可读形式：修饰键与主键分离、主键大写；书写顺序如实反映（不擅自重排）。
    #[test]
    fn human_trigger_separates_modifiers_from_the_key() {
        // 修饰键顺序如实反映书写顺序（GTK 触发串的顺序本身有意义，不擅自归一）。
        assert_eq!(human_trigger("<Alt><Control>d"), "Alt+Ctrl+D");
        assert_eq!(human_trigger("<Control><Alt>d"), "Ctrl+Alt+D");
        // 同一修饰键集合的不同书写顺序产出不同提示 ⇒ 动作表里的书写顺序必须固定（由唯一性断言兜底）。
        assert_ne!(human_trigger("<Alt><Control>d"), human_trigger("<Control><Alt>d"));
    }

    #[test]
    fn human_trigger_renders_readable_shortcut() {
        assert_eq!(human_trigger("<Control><Alt>d"), "Ctrl+Alt+D");
        assert_eq!(human_trigger("<Control><Alt>1"), "Ctrl+Alt+1");
        assert_eq!(human_trigger("<Shift><Control>x"), "Shift+Ctrl+X");
    }

    #[test]
    fn spec_lookup_covers_every_registered_action() {
        for entry in SHORTCUTS {
            assert_eq!(spec(entry.id).map(|item| item.trigger), Some(entry.trigger), "动作 {} 必须可查", entry.id);
        }
        assert!(spec("not-exist").is_none(), "未知动作必须返回 None");
    }

    /// 动作表与「无障碍描述注入点」必须一一对应：注册了快捷键却没有控件提示 = 用户无从发现。
    /// 用源码扫描锁定（ui_build.rs 里 `describe(&控件, "动作 id")` 的 id 集合）。
    #[test]
    fn every_action_has_a_control_carrying_its_description() {
        let source = include_str!("ui_build.rs");
        for entry in SHORTCUTS {
            let needle = format!("\"{}\"", entry.id);
            assert!(source.contains(&needle), "动作 {} 已注册快捷键但无控件注入无障碍描述（ui_build.rs 缺 describe 调用）", entry.id);
        }
    }
}
