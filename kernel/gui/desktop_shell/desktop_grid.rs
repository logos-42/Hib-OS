//! 桌面图标网格：固定 64×64 单元格，拖拽自动吸附，hover / 选中 / 拖拽预览三态。
//!
//! 桌面入口与 Dock 共用同一套语义页面：点日历图标打开 CALENDAR 页面，
//! 点备忘录打开 NOTES 页面，依此类推。

use super::super::intent::PageKind;
use super::super::surface::{Rect, Surface};
use super::glyphs::Glyph;
use super::{GRID, TOPBAR_H};

/// 图标选中/悬停时的强调色（与 Dock、顶栏一致）。
const ACCENT: u32 = 0xFF8B9CF5;
/// 图标方块边长。
const TILE: i32 = 32;
/// 方块下标签占用的高度（参与命中测试，让点文字也能打开）。
const LABEL_H: i32 = 14;
/// 桌面图标标签字号：比正文小一档，仍用真实字体。
const LABEL_PX: f32 = 9.5;
/// 桌面图标网格留白：左上角起排，避开顶栏。
const MARGIN_X: i32 = 28;
const MARGIN_Y: i32 = 24;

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

/// 桌面入口，顺序与 Dock 保持一致（用户在两处看到同一套排列）：
/// 日历 / 备忘录 / 图书 / 文件 / 对话 / 任务 / 设置。
fn builtin_icons() -> Vec<DesktopIcon> {
    vec![
        DesktopIcon::with_page("CAL", 0, 0, PageKind::Calendar),
        DesktopIcon::with_page("NOTE", 1, 0, PageKind::Notes),
        DesktopIcon::with_page("BOOK", 2, 0, PageKind::Books),
        DesktopIcon::with_page("FILE", 3, 0, PageKind::Files),
        DesktopIcon::with_page("CHAT", 4, 0, PageKind::Conversation),
        DesktopIcon::with_page("TASK", 5, 0, PageKind::Tasks),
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
        // 标签画在方块下方，可用宽度是一整个网格（64px），8 个字符以内不会串行。
        let tag: String = m.name.chars().take(8).collect();
        icons.push(DesktopIcon::new(&tag, gx, 0));
        gx += 1;
    }
    icons
}

/// 第 `i` 个图标的像素矩形（draw / hit 共用）。
///
/// 从左上角起排，而不是在屏幕中央漂浮：桌面图标是"入口列表"，需要稳定的
/// 空间锚点；居中会因为图标数量变化整体左右跳动。
pub fn icon_rect(i: usize, frame_w: u32, frame_h: u32, count: usize) -> Rect {
    let _ = (frame_h, count);
    // 一行放不下时自动换行（AI 生成的 app 会不断追加，不能横向溢出屏幕）。
    let cols = (((frame_w as i32 - 2 * MARGIN_X) / GRID).max(1)) as usize;
    let (row, col) = (i / cols, i % cols);
    Rect::new(
        MARGIN_X + col as i32 * GRID + (GRID - TILE) / 2,
        TOPBAR_H + MARGIN_Y + row as i32 * GRID,
        TILE as u32,
        TILE as u32,
    )
}

/// 图标在页面语义上对应的矢量字形；AI 生成的 app 没有固定页面，用通用网格字形。
fn glyph_of(icon: &DesktopIcon) -> Glyph {
    match icon.page {
        Some(PageKind::Calendar) => Glyph::Calendar,
        Some(PageKind::Notes) => Glyph::Notes,
        Some(PageKind::Books) => Glyph::Books,
        Some(PageKind::Files) => Glyph::Files,
        Some(PageKind::Conversation) => Glyph::Conversation,
        Some(PageKind::Tasks) => Glyph::Tasks,
        Some(PageKind::Settings) => Glyph::Settings,
        Some(PageKind::Permission) => Glyph::Permission,
        Some(PageKind::Observation) => Glyph::Notification,
        Some(PageKind::Advanced) => Glyph::Advanced,
        // AI 生成的 app 没有固定页面：用通用窗口字形，而不是启动台的点阵。
        _ => Glyph::App,
    }
}

/// 命中桌面图标，返回应打开的页面。
pub fn hit(x: i32, y: i32, frame_w: u32, frame_h: u32) -> Option<PageKind> {
    let all = icons();
    for (i, icon) in all.iter().enumerate() {
        let r = icon_rect(i, frame_w, frame_h, all.len());
        // 命中区域向下延伸到标签，点名字也能打开。
        let target = Rect::new(r.x, r.y, r.w, r.h + LABEL_H as u32);
        if target.contains(x, y) {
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
        // 三态用底色深浅区分，选中态再加一圈强调色描边。
        let (bg, ring, ink) = match icon.state {
            IconState::Hover => (0xFF232838, 0xFF4A5578, 0xFFE8EAF2),
            IconState::Selected => (0xFF2B3244, ACCENT, 0xFFE8EAF2),
            IconState::Dragging => (0xFF323A50, ACCENT, 0xFFE8EAF2),
            IconState::Normal => (0xFF1E222E, 0xFF32384A, 0xFFB8BEDA),
        };
        frame.fill_round_rect(r, 7, bg);
        frame.draw_rect(r.x, r.y, r.w, r.h, ring, 1);
        // 字形画在方块正中：16px 网格，左右各留 8px。
        glyph_of(icon).draw(frame, r.x + 8, r.y + 8, 16, ink);
        // 标签在方块下方居中；超长按 8 字符截断，避免相邻图标串行。
        // 与全系统一致用真实字体（比例字形），并用真实度量居中。
        let label: String = icon.label.chars().take(8).collect();
        let lw = super::super::text_render::measure(&label, LABEL_PX);
        let lx = r.x + ((TILE as f32 - lw as f32) / 2.0).round() as i32;
        let lc = if icon.state == IconState::Normal { 0xFFC7CCE4 } else { 0xFFF2F4FB };
        let ly = r.bottom() + 1;
        // 壁纸可能是亮色：先画一圈近黑描边，再填字，任何底色上都保持可读。
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            super::super::text_render::draw_text(
                frame,
                lx + dx,
                ly + dy,
                &label,
                LABEL_PX,
                0xC0000000,
                r.x + GRID - 2,
            );
        }
        super::super::text_render::draw_text(
            frame,
            lx,
            ly,
            &label,
            LABEL_PX,
            lc,
            r.x + GRID - 2,
        );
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
    fn builtin_icons_follow_dock_order() {
        let builtins = builtin_icons();
        assert_eq!(builtins.len(), 7);
        let pages: Vec<_> = builtins.iter().map(|i| i.page).collect();
        assert_eq!(
            pages,
            vec![
                Some(PageKind::Calendar),
                Some(PageKind::Notes),
                Some(PageKind::Books),
                Some(PageKind::Files),
                Some(PageKind::Conversation),
                Some(PageKind::Tasks),
                Some(PageKind::Settings),
            ]
        );
        // 命中测试用的是图标矩形本身。
        let all = icons();
        let r = icon_rect(1, 960, 600, all.len());
        assert_eq!(hit(r.x + 2, r.y + 2, 960, 600), Some(PageKind::Notes));
        // 点标签区域也能打开（标签在方块下方 14px 内）。
        assert_eq!(hit(r.x + 2, r.y + 40, 960, 600), Some(PageKind::Notes));
    }

    #[test]
    fn ai_app_uses_generic_window_glyph() {
        // AI 生成的 app 没有 PageKind，不能借用启动台的点阵（会和 Dock 的 LPAD 混淆）。
        let app = DesktopIcon::new("demo", 9, 0);
        assert_eq!(glyph_of(&app), Glyph::App);
        let cal = DesktopIcon::with_page("CAL", 0, 0, PageKind::Calendar);
        assert_eq!(glyph_of(&cal), Glyph::Calendar);
    }

    #[test]
    fn label_band_is_inside_hit_area() {
        // 标签画在方块下方；点标签也必须能打开（否则用户会觉得点了没反应）。
        let all = icons();
        let r = icon_rect(0, 960, 600, all.len());
        let above = hit(r.x + 2, r.bottom() + 1, 960, 600);
        assert!(above.is_some());
    }

    #[test]
    fn icons_anchor_top_left() {
        // 第一个图标贴着左上角的安全边距，而不是屏幕水平居中。
        let r = icon_rect(0, 960, 600, 8);
        assert_eq!(r.x, MARGIN_X + (GRID - TILE) / 2);
        assert_eq!(r.y, TOPBAR_H + MARGIN_Y);
        // 同一行第二个紧挨着，间距一个网格。
        let r2 = icon_rect(1, 960, 600, 8);
        assert_eq!(r2.x - r.x, GRID);
        assert_eq!(r2.y, r.y);
    }

    #[test]
    fn icons_wrap_when_row_is_full() {
        // 960px 宽一行最多 14 个；15 个时必须换到第二行而不是溢出。
        let a = icon_rect(0, 960, 600, 15);
        let b = icon_rect(14, 960, 600, 15);
        assert!(b.y > a.y, "第 15 个图标应换行");
        assert!(b.right() <= 960, "换行后的图标不能超出屏幕");
    }
}
