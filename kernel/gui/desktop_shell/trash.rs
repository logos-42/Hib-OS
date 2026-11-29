//! 垃圾桶 —— 固定在桌面最右下角的独立入口（不属于 Dock）。
//!
//! 这里同时保存「已删除条目」的真实状态：任何删除流程调用 [`push`]，
//! 图标上的角标与 TRASH 页面都会立即反映出来。

use std::sync::{Mutex, OnceLock};

use super::super::surface::{palette, Rect, Surface};
use super::super::text_render;

/// 垃圾桶区域大小。
const W: i32 = 56;
const H: i32 = 64;
/// 距屏幕右下角的边距。
const MARGIN: i32 = 8;

fn store() -> &'static Mutex<Vec<String>> {
    static TRASH: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    TRASH.get_or_init(|| Mutex::new(Vec::new()))
}

/// 把一个条目放进垃圾桶（重复名字按多次删除记录）。
pub fn push(name: &str) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(name.to_string());
}

/// 当前垃圾桶内容。
pub fn list() -> Vec<String> {
    store().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// 条目数量（图标角标用）。
pub fn count() -> usize {
    store().lock().unwrap_or_else(|e| e.into_inner()).len()
}

/// 清空垃圾桶。
pub fn empty() -> usize {
    let mut t = store().lock().unwrap_or_else(|e| e.into_inner());
    let n = t.len();
    t.clear();
    n
}

/// 垃圾桶矩形（draw 与 hit 共用同一份几何）。
pub fn rect(frame_w: u32, frame_h: u32) -> Rect {
    Rect::new(
        frame_w as i32 - W - MARGIN,
        frame_h as i32 - H - MARGIN,
        W as u32,
        H as u32,
    )
}

/// 命中垃圾桶。
pub fn hit(x: i32, y: i32, frame_w: u32, frame_h: u32) -> bool {
    rect(frame_w, frame_h).contains(x, y)
}

/// 画垃圾桶：金属桶身 + 桶盖 + 提手 + 计数角标。
pub fn draw(frame: &mut Surface) {
    let r = rect(frame.width(), frame.height());
    let (x, y) = (r.x, r.y);

    // 悬停底板（透明感：只在桶下方铺一条很淡的阴影）。
    frame.fill_rect(x + 8, y + 50, 40, 2, 0x33161A24);

    let body = 0xFF2A3040;
    let line = 0xFF454B5E;
    let label = 0xFFB9BCC4;

    // 桶盖 + 提手。
    frame.fill_rect(x + 10, y + 16, 36, 4, line);
    frame.fill_rect(x + 22, y + 11, 12, 4, line);
    // 桶身。
    frame.fill_rect(x + 13, y + 22, 30, 26, body);
    frame.draw_rect(x + 13, y + 22, 30, 26, line, 1);
    // 三条竖向凹槽。
    for i in 0..3 {
        frame.fill_rect(x + 20 + i * 7, y + 26, 1, 18, line);
    }
    // 标签。
    frame.draw_ui_text(x + 10, y + 50, "TRASH", label, x + W - 2);

    // 计数角标。
    let n = count();
    if n > 0 {
        let text = if n > 99 { "99+".to_string() } else { n.to_string() };
        let bw = 16 + (text.len() as i32 - 1) * 6;
        let bx = x + W - bw - 4;
        let by = y + 6;
        frame.fill_round_rect(Rect::new(bx, by, bw as u32, 14), 7, palette::RED);
        text_render::draw_text(frame, bx + 5, by + 1, &text, 9.0, 0xFF1A1014, bx + bw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trash_sits_in_bottom_right_corner() {
        let r = rect(960, 600);
        assert_eq!(r.right(), 960 - MARGIN);
        assert_eq!(r.bottom(), 600 - MARGIN);
        assert!(hit(920, 560, 960, 600));
        assert!(!hit(400, 560, 960, 600));
    }

    #[test]
    fn push_and_empty_roundtrip() {
        let _ = empty();
        push("old.txt");
        assert_eq!(count(), 1);
        assert_eq!(empty(), 1);
        assert_eq!(count(), 0);
    }

    #[test]
    fn draw_paints_something() {
        let mut s = Surface::filled(960, 600, palette::BASE);
        draw(&mut s);
        let r = rect(960, 600);
        let mut lit = 0;
        for yy in r.y..r.bottom() {
            for xx in r.x..r.right() {
                if s.get(xx, yy) != Some(palette::BASE) {
                    lit += 1;
                }
            }
        }
        assert!(lit > 200, "垃圾桶应画出可见像素: {}", lit);
    }
}
