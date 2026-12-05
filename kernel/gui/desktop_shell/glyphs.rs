//! 线性图标集 —— Dock、顶栏、启动台共用同一套几何图形。
//!
//! 全部用矩形/直线/圆绘制，零字体、零外部资源；颜色由调用方给定，
//! 因此同一图标可以在常态、悬停、激活三种状态间复用。

use super::super::surface::Surface;

/// 图标种类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Launchpad,
    /// 通用 app 窗口（AI 生成的 app 没有固定页面，用它区分于启动台的点阵）。
    App,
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
    Trash,
    Search,
    Bluetooth,
    Volume,
    Mute,
    Wifi,
}

impl Glyph {
    /// 画在 `(x, y)` 起点、边长 `size` 的方框内。
    pub fn draw(self, frame: &mut Surface, x: i32, y: i32, size: i32, color: u32) {
        let u = (size / 16).max(1);
        let s = |v: i32| v * u;
        let fx = |v: i32| x + s(v);
        let fy = |v: i32| y + s(v);
        let rect = |frame: &mut Surface, rx: i32, ry: i32, rw: i32, rh: i32| {
            frame.fill_rect(fx(rx), fy(ry), (rw * u) as u32, (rh * u) as u32, color);
        };
        let line = |frame: &mut Surface, x1: i32, y1: i32, x2: i32, y2: i32| {
            frame.draw_line(fx(x1), fy(y1), fx(x2), fy(y2), color);
        };
        match self {
            Glyph::Launchpad => {
                for gy in 0..3 {
                    for gx in 0..3 {
                        rect(frame, 2 + gx * 5, 2 + gy * 5, 3, 3);
                    }
                }
            }
            Glyph::App => {
                // 一个带标题栏的窗口：外框 + 顶部实心条 + 两行内容。
                frame.draw_rect(fx(2), fy(3), (12 * u) as u32, (11 * u) as u32, color, u as u32);
                rect(frame, 2, 3, 12, 2);
                rect(frame, 4, 8, 4, 1);
                rect(frame, 4, 10, 7, 1);
            }
            Glyph::Calendar => {
                frame.draw_rect(fx(1), fy(2), (14 * u) as u32, (14 * u) as u32, color, u as u32);
                rect(frame, 1, 2, 14, 3);
                rect(frame, 4, 0, 2, 3);
                rect(frame, 11, 0, 2, 3);
                rect(frame, 5, 7, 2, 2);
                rect(frame, 9, 7, 2, 2);
                rect(frame, 5, 10, 6, 1);
            }
            Glyph::Notes => {
                frame.draw_rect(fx(2), fy(1), (12 * u) as u32, (14 * u) as u32, color, u as u32);
                rect(frame, 4, 5, 8, 1);
                rect(frame, 4, 8, 8, 1);
                rect(frame, 4, 11, 5, 1);
            }
            Glyph::Books => {
                rect(frame, 2, 2, 3, 13);
                rect(frame, 6, 3, 3, 12);
                rect(frame, 10, 2, 3, 13);
                rect(frame, 1, 15, 13, 1);
            }
            Glyph::Files => {
                rect(frame, 2, 3, 6, 2);
                frame.draw_rect(fx(1), fy(5), (14 * u) as u32, (10 * u) as u32, color, u as u32);
                rect(frame, 3, 8, 10, 1);
            }
            Glyph::Conversation => {
                frame.draw_rect(fx(1), fy(2), (14 * u) as u32, (10 * u) as u32, color, u as u32);
                rect(frame, 4, 12, 3, 2);
                rect(frame, 4, 13, 2, 1);
                rect(frame, 4, 6, 8, 1);
                rect(frame, 4, 9, 5, 1);
            }
            Glyph::Tasks => {
                for i in 0..3 {
                    let oy = 2 + i * 5;
                    frame.draw_rect(fx(2), fy(oy), (3 * u) as u32, (3 * u) as u32, color, u as u32);
                    rect(frame, 7, oy + 1, 7, 1);
                }
            }
            Glyph::Settings => {
                frame.draw_circle(fx(8), fy(8), s(4), color, u as u32);
                rect(frame, 7, 0, 2, 3);
                rect(frame, 7, 13, 2, 3);
                rect(frame, 0, 7, 3, 2);
                rect(frame, 13, 7, 3, 2);
            }
            Glyph::Permission => {
                rect(frame, 3, 2, 10, 7);
                rect(frame, 4, 9, 8, 2);
                rect(frame, 6, 11, 4, 2);
                rect(frame, 7, 13, 2, 1);
                rect(frame, 7, 5, 2, 3);
            }
            Glyph::Notification => {
                frame.fill_circle(fx(8), fy(7), s(4), color);
                rect(frame, 4, 7, 8, 5);
                rect(frame, 3, 12, 10, 1);
                rect(frame, 7, 13, 2, 2);
            }
            Glyph::Advanced => {
                for (i, knob) in [(2, 5), (7, 10), (12, 7)].iter().enumerate() {
                    let yy = 2 + i as i32 * 5;
                    rect(frame, 1, yy, 14, 1);
                    rect(frame, knob.1, yy - 1, 2, 3);
                }
            }
            Glyph::Trash => {
                rect(frame, 2, 3, 12, 2);
                rect(frame, 6, 1, 4, 2);
                rect(frame, 3, 6, 10, 8);
                frame.draw_rect(fx(3), fy(6), (10 * u) as u32, (8 * u) as u32, color, u as u32);
                for i in 0..3 {
                    rect(frame, 5 + i * 3, 8, 1, 4);
                }
            }
            Glyph::Search => {
                frame.draw_circle(fx(7), fy(7), s(5), color, u as u32);
                line(frame, 10, 10, 14, 14);
            }
            Glyph::Bluetooth => {
                line(frame, 8, 1, 8, 15);
                line(frame, 8, 1, 12, 5);
                line(frame, 12, 5, 5, 12);
                line(frame, 5, 4, 12, 11);
                line(frame, 12, 11, 8, 15);
            }
            Glyph::Volume => {
                rect(frame, 1, 6, 3, 4);
                rect(frame, 4, 4, 2, 8);
                rect(frame, 6, 2, 2, 12);
                line(frame, 10, 5, 12, 8);
                line(frame, 12, 8, 10, 11);
                line(frame, 12, 3, 14, 8);
                line(frame, 14, 8, 12, 13);
            }
            Glyph::Mute => {
                rect(frame, 1, 6, 3, 4);
                rect(frame, 4, 4, 2, 8);
                rect(frame, 6, 2, 2, 12);
                line(frame, 10, 5, 14, 11);
                line(frame, 14, 5, 10, 11);
            }
            Glyph::Wifi => {
                frame.fill_circle(fx(8), fy(13), s(1), color);
                line(frame, 3, 8, 8, 4);
                line(frame, 8, 4, 13, 8);
                line(frame, 1, 5, 8, 0);
                line(frame, 8, 0, 15, 5);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::surface::palette;

    #[test]
    fn every_glyph_paints_pixels() {
        for g in [
            Glyph::Launchpad,
            Glyph::Calendar,
            Glyph::Notes,
            Glyph::Books,
            Glyph::Files,
            Glyph::Conversation,
            Glyph::Tasks,
            Glyph::Settings,
            Glyph::Permission,
            Glyph::Notification,
            Glyph::Advanced,
            Glyph::Trash,
            Glyph::Search,
            Glyph::Bluetooth,
            Glyph::Volume,
            Glyph::Mute,
            Glyph::Wifi,
        ] {
            let mut s = Surface::filled(20, 20, palette::BASE);
            g.draw(&mut s, 2, 2, 16, 0xFFFFFFFF);
            assert!(s.lit_pixels() > 5, "{:?} 应画出可见像素", g);
        }
    }
}
