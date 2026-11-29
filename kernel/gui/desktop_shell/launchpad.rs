//! 启动台 —— 全屏应用网格，从 Dock 第一个图标或顶栏搜索入口打开。
//!
//! 启动台不是「另一个窗口」：它是一层覆盖在桌面之上的应用索引，
//! 点击任意图标等价于打开对应的语义页面（SEARCH 则打开命令板）。

use std::cell::RefCell;

use super::super::intent::PageKind;
use super::super::surface::{palette, Rect, Surface};
use super::super::text_render;
use super::glyphs::Glyph;

const COLS: i32 = 6;
const TILE_W: i32 = 108;
const TILE_H: i32 = 104;
const ICON: i32 = 40;

/// 一个启动台磁贴。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tile {
    Page(PageKind),
    Search,
}

impl Tile {
    pub fn label(self) -> &'static str {
        match self {
            Tile::Page(p) => p.label_en(),
            Tile::Search => "SEARCH",
        }
    }

    pub fn glyph(self) -> Glyph {
        match self {
            Tile::Page(PageKind::Calendar) => Glyph::Calendar,
            Tile::Page(PageKind::Notes) => Glyph::Notes,
            Tile::Page(PageKind::Books) => Glyph::Books,
            Tile::Page(PageKind::Files) => Glyph::Files,
            Tile::Page(PageKind::Conversation) => Glyph::Conversation,
            Tile::Page(PageKind::Tasks) => Glyph::Tasks,
            Tile::Page(PageKind::Observation) => Glyph::Advanced,
            Tile::Page(PageKind::Permission) => Glyph::Permission,
            Tile::Page(PageKind::Settings) => Glyph::Settings,
            Tile::Page(PageKind::Advanced) => Glyph::Advanced,
            Tile::Page(PageKind::Trash) => Glyph::Trash,
            Tile::Page(_) => Glyph::Files,
            Tile::Search => Glyph::Search,
        }
    }
}

/// 启动台固定磁贴顺序（前两个是用户最常用的个人应用）。
pub fn tiles() -> Vec<Tile> {
    vec![
        Tile::Page(PageKind::Calendar),
        Tile::Page(PageKind::Notes),
        Tile::Page(PageKind::Books),
        Tile::Page(PageKind::Files),
        Tile::Page(PageKind::Conversation),
        Tile::Page(PageKind::Tasks),
        Tile::Page(PageKind::Observation),
        Tile::Page(PageKind::Permission),
        Tile::Page(PageKind::Settings),
        Tile::Page(PageKind::Advanced),
        Tile::Page(PageKind::Trash),
        Tile::Search,
    ]
}

#[derive(Debug)]
pub struct Launchpad {
    pub open: bool,
}

impl Launchpad {
    fn new() -> Self {
        Self { open: false }
    }
}

thread_local! {
    /// 启动台是单线程桌面会话的瞬时状态；用 thread-local 既符合真实 GUI
    /// （只有一个事件循环线程），也让并行测试彼此隔离。
    static LAUNCHPAD: RefCell<Launchpad> = RefCell::new(Launchpad::new());
}

pub fn is_open() -> bool {
    LAUNCHPAD.with(|l| l.borrow().open)
}

pub fn toggle() {
    LAUNCHPAD.with(|l| {
        let mut l = l.borrow_mut();
        l.open = !l.open;
    });
}

pub fn close() {
    LAUNCHPAD.with(|l| l.borrow_mut().open = false);
}

/// 网格起点（draw / hit 共用）。
fn grid_origin(frame_w: u32, frame_h: u32, count: usize) -> (i32, i32) {
    let rows = ((count as i32) + COLS - 1) / COLS;
    let total_w = COLS * TILE_W;
    let total_h = rows * TILE_H;
    (
        (frame_w as i32 - total_w) / 2,
        (frame_h as i32 - total_h) / 2 + 16,
    )
}

/// 第 `i` 个磁贴的矩形。
pub fn tile_rect(i: usize, frame_w: u32, frame_h: u32, count: usize) -> Rect {
    let (ox, oy) = grid_origin(frame_w, frame_h, count);
    let col = i as i32 % COLS;
    let row = i as i32 / COLS;
    Rect::new(ox + col * TILE_W, oy + row * TILE_H, TILE_W as u32, TILE_H as u32)
}

/// 启动台命中结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// 点中某个磁贴。
    Tile(Tile),
    /// 点在启动台空白处：关闭启动台。
    Outside,
}

/// 命中启动台（仅在打开状态）。
pub fn hit(x: i32, y: i32, frame_w: u32, frame_h: u32) -> Option<Hit> {
    if !is_open() {
        return None;
    }
    let all = tiles();
    for (i, tile) in all.iter().enumerate() {
        if tile_rect(i, frame_w, frame_h, all.len()).contains(x, y) {
            return Some(Hit::Tile(*tile));
        }
    }
    Some(Hit::Outside)
}

/// 画启动台：半透明遮罩 + 居中标题 + 应用网格 + 底部提示。
pub fn draw(frame: &mut Surface) {
    if !is_open() {
        return;
    }
    let (fw, fh) = (frame.width(), frame.height());

    // 1) 遮罩：压暗桌面，让图标成为唯一焦点。
    let scrim = 0xE00A0B12;
    for y in 0..fh as i32 {
        for x in 0..fw as i32 {
            frame.blend(x, y, scrim);
        }
    }

    // 2) 标题。
    let title = "LAUNCHPAD";
    let tw = text_render::measure_width(title, 22) as i32;
    text_render::draw_text(
        frame,
        (fw as i32 - tw) / 2,
        34,
        title,
        22.0,
        text_render::FG,
        fw as i32 - 20,
    );
    frame.fill_rect((fw as i32 - tw) / 2, 64, tw as u32, 2, text_render::ACCENT);

    // 3) 磁贴。
    let all = tiles();
    for (i, tile) in all.iter().enumerate() {
        let r = tile_rect(i, fw, fh, all.len());
        frame.fill_round_rect(r, 14, 0x2A1E222E);
        frame.draw_rect(r.x, r.y, r.w, r.h, 0x3A454B5E, 1);
        let icon_x = r.x + (TILE_W - ICON) / 2;
        let icon_y = r.y + 18;
        tile.glyph().draw(frame, icon_x, icon_y, ICON, 0xFFE8EAF2);
        let label = tile.label();
        let lw = Surface::text_width(label, 1) as i32;
        let color = if matches!(tile, Tile::Page(PageKind::Trash)) {
            0xFFB9BCC4
        } else {
            palette::SUBTEXT0
        };
        frame.draw_ui_text(r.x + (TILE_W - lw) / 2, r.y + 72, label, color, r.right());
    }

    // 4) 底部提示。
    let hint = "CLICK AN APP   -   ESC TO CLOSE";
    let hw = text_render::measure_width(hint, 11) as i32;
    text_render::draw_text(
        frame,
        (fw as i32 - hw) / 2,
        fh as i32 - 34,
        hint,
        11.0,
        0xFF7A7F92,
        fw as i32 - 20,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_cover_required_apps() {
        let all = tiles();
        for p in [
            PageKind::Calendar,
            PageKind::Notes,
            PageKind::Books,
            PageKind::Settings,
        ] {
            assert!(all.contains(&Tile::Page(p)), "启动台应包含 {:?}", p);
        }
        assert!(all.contains(&Tile::Search));
    }

    #[test]
    fn tile_hit_matches_draw_geometry() {
        close();
        assert_eq!(hit(0, 0, 960, 600), None, "关闭时不拦截点击");
        toggle();
        let r = tile_rect(0, 960, 600, tiles().len());
        assert_eq!(
            hit(r.x + 2, r.y + 2, 960, 600),
            Some(Hit::Tile(tiles()[0]))
        );
        assert_eq!(hit(2, 2, 960, 600), Some(Hit::Outside));
        close();
    }

    #[test]
    fn draw_darkens_background() {
        toggle();
        let mut s = Surface::filled(960, 600, palette::BASE);
        draw(&mut s);
        assert_ne!(s.get(4, 4), Some(palette::BASE));
        close();
    }
}
