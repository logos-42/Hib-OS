//! Dock：桌面底部的程序坞（常驻 / 条件显示 / 隐藏三态 + 自动隐藏）。
//!
//! 布局是居中的浮动圆角面板，而不是通栏任务栏：图标按 48px 步进排布，
//! 第一个图标固定是「启动台」，其余是日历 / 备忘录 / 图书 / 文件 / 对话 /
//! 任务 / 设置；权限、通知、高级工具按需出现。

use super::super::intent::PageKind;
use super::super::surface::{palette, Rect, Surface};
use super::super::window::Window;
use super::glyphs::Glyph;
use super::DOCK_H;

/// 强调色（与顶栏 / 工作区保持一致）。
const ACCENT: u32 = 0xFF8B9CF5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Launchpad,
    Calendar,
    Notes,
    Books,
    Files,
    Conversation,
    Tasks,
    Settings,
    Permission,
    Notification,
    Advanced,
}

impl Icon {
    /// Dock 上显示的三字母短标签（位图字形只覆盖 ASCII）。
    fn label(self) -> &'static str {
        match self {
            Icon::Launchpad => "LPAD",
            Icon::Calendar => "CAL",
            Icon::Notes => "NOTE",
            Icon::Books => "BOOK",
            Icon::Files => "FILE",
            Icon::Conversation => "CHAT",
            Icon::Tasks => "TASK",
            Icon::Settings => "SET",
            Icon::Permission => "PERM",
            Icon::Notification => "ALRT",
            Icon::Advanced => "ADV",
        }
    }

    fn glyph(self) -> Glyph {
        match self {
            Icon::Launchpad => Glyph::Launchpad,
            Icon::Calendar => Glyph::Calendar,
            Icon::Notes => Glyph::Notes,
            Icon::Books => Glyph::Books,
            Icon::Files => Glyph::Files,
            Icon::Conversation => Glyph::Conversation,
            Icon::Tasks => Glyph::Tasks,
            Icon::Settings => Glyph::Settings,
            Icon::Permission => Glyph::Permission,
            Icon::Notification => Glyph::Notification,
            Icon::Advanced => Glyph::Advanced,
        }
    }

    /// 图标对应的全屏工作区页面；启动台不是页面（它是覆盖层）。
    pub fn page(self) -> Option<PageKind> {
        match self {
            Icon::Launchpad => None,
            Icon::Calendar => Some(PageKind::Calendar),
            Icon::Notes => Some(PageKind::Notes),
            Icon::Books => Some(PageKind::Books),
            Icon::Files => Some(PageKind::Files),
            Icon::Conversation => Some(PageKind::Conversation),
            Icon::Tasks => Some(PageKind::Tasks),
            Icon::Settings => Some(PageKind::Settings),
            Icon::Permission => Some(PageKind::Permission),
            Icon::Notification => Some(PageKind::Observation),
            Icon::Advanced => Some(PageKind::Advanced),
        }
    }
}

const ICON_ORDER: [Icon; 11] = [
    Icon::Launchpad,
    Icon::Calendar,
    Icon::Notes,
    Icon::Books,
    Icon::Files,
    Icon::Conversation,
    Icon::Tasks,
    Icon::Settings,
    Icon::Permission,
    Icon::Notification,
    Icon::Advanced,
];

const ICON_W: i32 = 40;
const ICON_STEP: i32 = 48;
const PAD_X: i32 = 10;
/// Dock 与屏幕底边的留白（浮动面板，不贴底）。
pub const BOTTOM_MARGIN: i32 = 8;

/// 可见图标数量。
fn visible_count(d: &Dock) -> usize {
    ICON_ORDER.iter().filter(|i| d.icon_visible(**i)).count()
}

/// Dock 面板矩形（draw / hit 共用）。
pub fn panel_rect(frame_w: u32, frame_h: u32, d: &Dock) -> Rect {
    let count = visible_count(d) as i32;
    let total_w = count * ICON_STEP - (ICON_STEP - ICON_W) + PAD_X * 2;
    Rect::new(
        (frame_w as i32 - total_w) / 2,
        frame_h as i32 - DOCK_H - BOTTOM_MARGIN,
        total_w as u32,
        DOCK_H as u32,
    )
}

/// 第 `i` 个可见图标的方块。
fn icon_rect(panel: Rect, i: i32) -> Rect {
    Rect::new(
        panel.x + PAD_X + i * ICON_STEP,
        panel.y + 8,
        ICON_W as u32,
        ICON_W as u32,
    )
}

/// Dock 命中结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockHit {
    /// 打开启动台覆盖层。
    Launchpad,
    /// 打开全屏语义页面。
    Page(PageKind),
}

/// 命中 Dock 图标；未命中返回 None。
pub fn hit(x: i32, y: i32, frame_w: u32, frame_h: u32) -> Option<DockHit> {
    let dock = super::dock_state();
    let d = dock.lock().unwrap_or_else(|e| e.into_inner());
    if !d.is_shown(y, frame_h as i32) {
        return None;
    }
    let panel = panel_rect(frame_w, frame_h, &d);
    if !panel.contains(x, y) {
        return None;
    }
    let mut i = 0;
    for icon in ICON_ORDER {
        if !d.icon_visible(icon) {
            continue;
        }
        if icon_rect(panel, i).contains(x, y) {
            return Some(match icon.page() {
                Some(p) => DockHit::Page(p),
                None => DockHit::Launchpad,
            });
        }
        i += 1;
    }
    None
}

#[derive(Debug)]
pub struct Dock {
    pub auto_hide: bool,
    pub revealed: bool,
    pub pending_permission: bool,
    pub unread: usize,
}

impl Dock {
    pub fn new() -> Self {
        // 默认常驻显示；「高级工具」需显式展开；自动隐藏作为可选项。
        Self { auto_hide: false, revealed: false, pending_permission: false, unread: 0 }
    }

    /// 三态可见性：常驻始终显示；条件图标按状态；隐藏图标需显式展开。
    pub fn icon_visible(&self, icon: Icon) -> bool {
        match icon {
            Icon::Launchpad
            | Icon::Calendar
            | Icon::Notes
            | Icon::Books
            | Icon::Files
            | Icon::Conversation
            | Icon::Tasks
            | Icon::Settings => true,
            Icon::Permission => self.pending_permission,
            Icon::Notification => self.unread > 0,
            // 高级工具需要显式展开（点击「更多」或快捷键）。
            Icon::Advanced => self.revealed,
        }
    }

    pub fn is_shown(&self, cursor_y: i32, frame_h: i32) -> bool {
        if !self.auto_hide {
            return true;
        }
        self.revealed || cursor_y >= frame_h - 8
    }
}

impl Default for Dock {
    fn default() -> Self {
        Self::new()
    }
}

pub fn draw(frame: &mut Surface, _windows: &[Window], _focused: Option<u64>) {
    let h = frame.height() as i32;
    let dock = super::dock_state();
    let d = dock.lock().unwrap_or_else(|e| e.into_inner());
    if !d.is_shown(0, h) {
        return;
    }
    let current = super::super::workspace::workspaces()
        .lock()
        .ok()
        .and_then(|w| w.current_kind());
    let launchpad_open = super::launchpad::is_open();
    let panel = panel_rect(frame.width(), frame.height(), &d);

    // 浮动面板：阴影 + 半透明底 + 细边框。
    frame.fill_round_rect(
        Rect::new(panel.x + 2, panel.y + 4, panel.w, panel.h),
        14,
        0x55101018,
    );
    frame.fill_round_rect(panel, 14, 0xF0161922);
    frame.draw_rect(panel.x, panel.y, panel.w, panel.h, 0xFF32384A, 1);

    let mut i = 0;
    for icon in ICON_ORDER {
        if !d.icon_visible(icon) {
            continue;
        }
        let r = icon_rect(panel, i);
        let active = match icon.page() {
            Some(p) => current == Some(p),
            None => launchpad_open,
        };
        if active {
            frame.fill_round_rect(r, 9, 0xFF232838);
            frame.draw_rect(r.x, r.y, r.w, r.h, palette::SURFACE1, 1);
        }
        let color = if active { ACCENT } else { 0xFFE8EAF2 };
        icon.glyph().draw(frame, r.x + 8, r.y + 4, 24, color);
        let label = icon.label();
        let lw = Surface::text_width(label, 1) as i32;
        frame.draw_ui_text(
            r.x + (ICON_W - lw) / 2,
            r.y + 29,
            label,
            if active { ACCENT } else { 0xFF9AA2B8 },
            r.right(),
        );
        // 运行指示点：当前页面 / 启动台。
        if active {
            frame.fill_circle(r.x + ICON_W / 2, panel.bottom() - 4, 2, ACCENT);
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_hides_conditional_icons() {
        let dock = Dock::new();
        assert!(!dock.icon_visible(Icon::Permission));
        assert!(!dock.icon_visible(Icon::Notification));
        assert!(!dock.icon_visible(Icon::Advanced));
        assert!(dock.icon_visible(Icon::Conversation));
        assert!(dock.icon_visible(Icon::Launchpad));
        assert!(dock.icon_visible(Icon::Calendar));
    }

    #[test]
    fn dock_reveals_conditional_icons() {
        let mut dock = Dock::new();
        dock.pending_permission = true;
        dock.unread = 2;
        dock.revealed = true;
        assert!(dock.icon_visible(Icon::Permission));
        assert!(dock.icon_visible(Icon::Notification));
        assert!(dock.icon_visible(Icon::Advanced));
    }

    #[test]
    fn auto_hide_respects_cursor() {
        let mut dock = Dock::new();
        // 默认常驻；开启自动隐藏后才按光标位置判定。
        assert!(dock.is_shown(100, 600));
        dock.auto_hide = true;
        assert!(!dock.is_shown(100, 600));
        assert!(dock.is_shown(596, 600));
    }

    #[test]
    fn hit_maps_each_icon_to_its_target() {
        let d = Dock::new();
        let panel = panel_rect(960, 600, &d);
        // 第一个图标是启动台。
        let r0 = icon_rect(panel, 0);
        assert_eq!(
            hit(r0.x + 2, r0.y + 2, 960, 600),
            Some(DockHit::Launchpad)
        );
        // 第二个是日历。
        let r1 = icon_rect(panel, 1);
        assert_eq!(
            hit(r1.x + 2, r1.y + 2, 960, 600),
            Some(DockHit::Page(PageKind::Calendar))
        );
        // 面板外不命中。
        assert_eq!(hit(2, 300, 960, 600), None);
    }
}
