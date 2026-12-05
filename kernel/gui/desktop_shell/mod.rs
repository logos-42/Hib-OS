//! 桌面外壳 —— 极简顶栏、网格桌面、浮动 Dock、启动台、垃圾桶。
//!
//! 外壳是一等语义层：顶栏左侧是系统标志、右侧是搜索 / 蓝牙 / 音量 / 联网 /
//! 时钟；桌面只是入口；Dock 图标分常驻 / 条件显示 / 隐藏三类；垃圾桶固定在
//! 最右下角；启动台是覆盖在桌面之上的应用索引。风格为极简现代，不是像素放大风。

pub mod desktop_grid;
pub mod dock;
pub mod glyphs;
pub mod launchpad;
pub mod notes_store;
pub mod status_menu;
pub mod topbar;
pub mod trash;

use std::sync::{Mutex, OnceLock};

use super::surface::Surface;
use super::window::Window;

pub const TOPBAR_H: i32 = 20;
pub const DOCK_H: i32 = 56;
pub const GRID: i32 = 64;

static DOCK: OnceLock<Mutex<dock::Dock>> = OnceLock::new();

pub fn dock_state() -> &'static Mutex<dock::Dock> {
    DOCK.get_or_init(|| Mutex::new(dock::Dock::new()))
}

/// 是否停在桌面（没有全屏页面、也没有打开启动台）。
pub fn on_desktop() -> bool {
    let page_open = super::workspace::workspaces()
        .lock()
        .map(|w| w.current.is_some())
        .unwrap_or(false);
    !page_open && !launchpad::is_open()
}

/// 合成外壳到帧缓冲的最上层。
///
/// 层级（从下到上）：桌面图标 / 垃圾桶 → Dock → 启动台 → 状态面板 → 顶栏。
/// 全屏页面打开时不画桌面图标与垃圾桶，避免压在页面内容上。
/// 桌面层：图标网格 + 垃圾桶。属于壁纸的一部分，必须画在窗口之下。
pub fn draw_desktop(frame: &mut Surface) {
    if on_desktop() {
        desktop_grid::draw(frame);
        trash::draw(frame);
    }
}

/// 合成浮动外壳到帧缓冲的最上层。
///
/// 层级（从下到上）：窗口 → 光标 → 命令板 → Dock → 启动台 → 状态面板 → 顶栏。
/// 桌面图标与垃圾桶不在这里画（见 [`draw_desktop`]），否则会压在窗口内容上。
pub fn draw_shell(frame: &mut Surface, windows: &[Window], focused: Option<u64>) {
    dock::draw(frame, windows, focused);
    launchpad::draw(frame);
    status_menu::draw(frame);
    topbar::draw(frame);
}

/// 关闭所有弹出层（点击桌面空白处时调用）。
pub fn close_popups() -> bool {
    let mut closed = false;
    if launchpad::is_open() {
        launchpad::close();
        closed = true;
    }
    if status_menu::is_open() {
        status_menu::close();
        closed = true;
    }
    closed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_draws_topbar_and_dock() {
        let mut s = Surface::filled(960, 600, 0xFF000000);
        // 桌面层（图标/垃圾桶）在窗口之下，由合成器单独调用，这里模拟同一顺序。
        draw_desktop(&mut s);
        draw_shell(&mut s, &[], None);
        // 顶栏底色。
        assert_eq!(s.get(0, 0), Some(0xFF161922));
        // Dock 面板在底边上方留白处。
        let d = dock::Dock::new();
        let p = dock::panel_rect(960, 600, &d);
        // 面板是半透明圆角底，最终像素会与壁纸混合；只要不再是最初的黑色即可。
        assert_ne!(s.get(p.x + 4, p.y + 28), Some(0xFF000000));
        // 右下角垃圾桶可见。
        let t = trash::rect(960, 600);
        assert_ne!(s.get(t.x + 14, t.y + 24), Some(0xFF000000));
    }

    /// 桌面层设计快照（默认忽略）。用法：
    /// `HIBOS_SHOT=/tmp/desk.bmp cargo test --lib desktop_snapshot -- --ignored`
    #[test]
    #[ignore]
    fn desktop_snapshot() {
        use crate::gui::compositor::Compositor;
        let path = std::env::var("HIBOS_SHOT").unwrap_or_else(|_| "desktop.bmp".into());
        let mut c = Compositor::new(960, 600);
        let frame = c.compose().clone();
        let n = crate::gui::bmp::save(&frame, &path).unwrap();
        println!("desktop {} bytes -> {}", n, path);
    }

    #[test]
    fn launchpad_covers_desktop_icons() {
        launchpad::toggle();
        let mut s = Surface::filled(960, 600, 0xFF000000);
        draw_shell(&mut s, &[], None);
        // 启动台遮罩把桌面压暗。
        assert_ne!(s.get(4, 300), Some(0xFF000000));
        launchpad::close();
    }
}
