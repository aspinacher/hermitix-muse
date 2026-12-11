//! 布局基础设施：响应式 Paned（窄窗纵堆）+ 离屏截图渲染（开发期验收钩子）。
//! 2026-12-07 自 ui.rs 拆出（规则 22：单文件 ≤800 行）；ui.rs 经
//! `use crate::ui_layout::{Responsive, capture_png};` 引用，原位置留指针。

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;

/// 离屏截图（临时验收钩子）：snapshot_child 抓取窗口内容渲染树 → gsk Renderer 落纹理 → 存 PNG。
pub(crate) fn capture_png(window: &gtk::ApplicationWindow, path: &std::path::Path) -> Result<(), String> {
    let width = window.width();
    let height = window.height();
    if width <= 0 || height <= 0 {
        return Err("窗口尚未完成布局（allocation 为空）".into());
    }
    let renderer = gtk::prelude::NativeExt::renderer(window).ok_or("窗口渲染器未就绪（未 realize）")?;
    let content = window.child().ok_or("窗口无内容子组件")?;
    let snapshot = gtk::Snapshot::new();
    // 先铺白底：root box 透明区域（窗口背景层不进子树快照）否则落 PNG 为黑色。
    let full = gtk::gsk::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
    snapshot.append_color(&gtk::gdk::RGBA::new(1.0, 1.0, 1.0, 1.0), &full);
    window.snapshot_child(&content, &snapshot);
    let node = snapshot.to_node().ok_or("快照节点为空")?;
    let bounds = gtk::gsk::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
    let texture = renderer.render_texture(&node, Some(&bounds));
    texture.save_to_png(path).map_err(|e| e.to_string())
}

/// 响应式布局的纯判定：宽度达到 min_wide 即宽屏左右分栏，否则窄屏纵向堆叠。
/// 提成纯函数是为了让断点边界可被单元测试覆盖（ADA-01 的验收锚点）。
pub(crate) fn orientation_for(width: i32, min_wide: i32) -> gtk::Orientation {
    if width >= min_wide {
        gtk::Orientation::Horizontal
    } else {
        gtk::Orientation::Vertical
    }
}

/// 响应式布局：按窗口宽度切换 Paned 主轴——宽屏左右分栏，窄屏（移动端尺寸）纵向堆叠。
#[derive(Clone)]
pub(crate) struct Responsive {
    entries: Rc<RefCell<Vec<PanedRule>>>,
}
struct PanedRule {
    paned: gtk::Paned,
    min_wide: i32,
    wide_position: i32,
    narrow_position: i32,
    last: gtk::Orientation,
}
impl Responsive {
    pub(crate) fn start(window: &gtk::ApplicationWindow) -> Self {
        let this = Responsive { entries: Rc::new(RefCell::new(Vec::new())) };
        let ticker = this.clone();
        let window = window.clone();
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(300), move || {
            let width = window.width();
            if width > 0 {
                ticker.apply(width);
            }
            gtk::glib::ControlFlow::Continue
        });
        this
    }
    pub(crate) fn register_paned(&self, paned: &gtk::Paned, min_wide: i32, wide_position: i32, narrow_position: i32) {
        let last = paned.orientation();
        self.entries.borrow_mut().push(PanedRule { paned: paned.clone(), min_wide, wide_position, narrow_position, last });
    }
    fn apply(&self, width: i32) {
        let mut entries = self.entries.borrow_mut();
        for rule in entries.iter_mut() {
            let want = orientation_for(width, rule.min_wide);
            if want != rule.last {
                rule.last = want;
                rule.paned.set_orientation(want);
                rule.paned.set_position(if want == gtk::Orientation::Horizontal { rule.wide_position } else { rule.narrow_position });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::orientation_for;

    /// 正例：宽度达到断点即宽屏左右分栏。
    #[test]
    fn responsive_switches_to_wide_at_the_breakpoint() {
        assert_eq!(orientation_for(880, 880), gtk::Orientation::Horizontal);
        assert_eq!(orientation_for(1280, 880), gtk::Orientation::Horizontal);
    }

    /// 反例：窄一像素即窄屏纵向堆叠（断点边界含等号，不含少一像素）。
    #[test]
    fn responsive_switches_to_narrow_below_the_breakpoint() {
        assert_eq!(orientation_for(879, 880), gtk::Orientation::Vertical);
        assert_eq!(orientation_for(320, 880), gtk::Orientation::Vertical);
    }
}
