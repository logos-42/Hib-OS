//! 桌面图标网格：固定 64×64 单元格，拖拽自动吸附，hover / 选中 / 拖拽预览三态。
//!
//! 桌面入口与 Dock 共用同一套语义页面：点日历图标打开 CALENDAR 页面，
//! 点备忘录打开 NOTES 页面，依此类推。

use super::super::intent::PageKind;
use super::super::surface::{Rect, Surface};
use super::{GRID, TOPBAR_H};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconState {
    Normal,
    Hover,
    Selected,
    Dragging,
}

#[derive(Clone, Debug)]
pub struct DesktopIcon {
    pub label: String,
    pub gx: i32,
    pub gy: i32,
    pub state: IconState,
    /// 对应的语义页面；AI 生成的 app 没有固定页面，为 None。
    pub page: Option<PageKind>,
}

impl DesktopIcon {
    pub fn new(label: &str, gx: i32, gy: i32) -> Self {
        Self {
            label: label.to_string(),
            gx,
            gy,
            state: IconState::Normal,
            page: None,
        }
    }

    pub fn with_page(label: &str, gx: i32, gy: i32, page: PageKind) -> Self {
        Self { page: Some(page), ..Self::new(label, gx, gy) }
    }

    pub fn pixel_pos(&self) -> (i32, i32) {
        (self.gx * GRID + 16, TOPBAR_H + self.gy * GRID + 16)
    }
}

/// 把任意像素坐标吸附到最近网格单元（返回行、列索引）。
pub fn snap_to_grid(x: i32, y: i32) -> (i32, i32) {
    let gx = if x >= 0 { x / GRID } else { (x - GRID + 1) / GRID };
    let gy = if y >= 0 { y / GRID } else { (y - GRID + 1) / GRID };
    (gx, gy)
}

/// 桌面入口：对话 / 任务 / 文件 / 日历 / 备忘录 / 图书 / 设置。
fn builtin_icons() -> Vec<DesktopIcon> {
    vec![
        DesktopIcon::with_page("CHAT", 0, 0, PageKind::Conversation),
        DesktopIcon::with_page("TASK", 1, 0, PageKind::Tasks),
        DesktopIcon::with_page("FILE", 2, 0, PageKind::Files),
        DesktopIcon::with_page("CAL", 3, 0, PageKind::Calendar),
        DesktopIcon::with_page("NOTE", 4, 0, PageKind::Notes),
        DesktopIcon::with_page("BOOK", 5, 0, PageKind::Books),
        DesktopIcon::with_page("SET", 6, 0, PageKind::Settings),
    ]
}

/// 当前全部桌面图标（内置入口 + AI 生成的 app）。
pub fn icons() -> Vec<DesktopIcon> {
    let mut icons = builtin_icons();
    let mut gx = icons.len() as i32;
    for m in crate::ai_factory::list_manifests() {
        if m.kind != "app" {
            continue;
        }
        let tag: String = m.name.chars().take(4).collect();
        icons.push(DesktopIcon::new(&tag, gx, 0));
        gx += 1;
    }
    icons
}

/// 第 `i` 个图标的像素矩形（draw / hit 共用）。
pub fn icon_rect(i: usize, frame_w: u32, frame_h: u32, count: usize) -> Rect {
    let total_w = count as i32 * GRID;
    let origin_x = (frame_w as i32 - total_w) / 2;
    let content_h = frame_h as i32 - TOPBAR_H;
    let origin_y = TOPBAR_H + content_h / 4;
    let col = i as i32;
    Rect::new(origin_x + col * GRID + (GRID - 32) / 2, origin_y, 32, 32)
}

/// 命中桌面图标，返回应打开的页面。
pub fn hit(x: i32, y: i32, frame_w: u32, frame_h: u32) -> Option<PageKind> {
    let all = icons();
    for (i, icon) in all.iter().enumerate() {
        if icon_rect(i, frame_w, frame_h, all.len()).contains(x, y) {
            return icon.page;
        }
    }
    None
}

pub fn draw(frame: &mut Surface) {
    let icons = icons();
    let count = icons.len();
    for (i, icon) in icons.iter().enumerate() {
        let r = icon_rect(i, frame.width(), frame.height(), count);
        let bg = match icon.state {
            IconState::Hover => 0xFF222736,
            IconState::Selected => 0xFF2B3244,
            IconState::Dragging => 0xFF323A50,
            IconState::Normal => 0xFF1E222E,
        };
        frame.fill_round_rect(r, 6, bg);
        frame.draw_rect(r.x, r.y, r.w, r.h, 0xFF32384A, 1);
        let label: String = icon.label.chars().take(4).collect();
        frame.draw_ui_text(r.x + 4, r.y + 10, &label, 0xFFE8EAF2, r.right() - 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_snaps_to_64px() {
        assert_eq!(snap_to_grid(70, 70), (1, 1));
        assert_eq!(snap_to_grid(64, 64), (1, 1));
        assert_eq!(snap_to_grid(10, 10), (0, 0));
    }

    #[test]
    fn icon_pixel_pos_aligned() {
        let icon = DesktopIcon::new("X", 2, 1);
        let (x, y) = icon.pixel_pos();
        assert_eq!(x % GRID, 16);
        assert!((y - TOPBAR_H) % GRID == 16);
    }

    #[test]
    fn builtin_icons_have_pages() {
        let builtins = builtin_icons();
        assert_eq!(builtins.len(), 7);
        assert_eq!(builtins[3].page, Some(PageKind::Calendar));
        assert_eq!(builtins[6].page, Some(PageKind::Settings));
        let all = icons();
        let r = icon_rect(4, 960, 600, all.len());
        assert_eq!(hit(r.x + 2, r.y + 2, 960, 600), Some(PageKind::Notes));
    }
}
