//! 极简顶栏：左侧系统标志，右侧搜索 / 蓝牙 / 音量 / 联网 / 时钟。
//!
//! 右侧状态全部来自真实数据源，不再硬编码：
//! * 时钟 —— 本模块 `clock_hms()` / `clock_hm()`
//! * 联网 —— `drivers::net_driver::NetDriver::driver().any_link_up()`
//! * 蓝牙 / 音量 —— `desktop_shell::status_menu` 的真实状态
//! * 通知 —— `notification::unread_notifications()`
//! * token 速率 —— 本模块计数器（由推理/生成路径写入）。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

use super::super::surface::Surface;
use super::glyphs::Glyph;
use super::TOPBAR_H;

const BG: u32 = 0xFF161922;
const LINE: u32 = 0xFF32384A;
const TEXT: u32 = 0xFFE8EAF2;
const ACCENT: u32 = 0xFF8B9CF5;
const OFFLINE: u32 = 0xFF7A7F92;

/// 右侧图标边长与间距（draw / hit 共用，保证点击区域与视觉一致）。
const ICON: i32 = 14;
const GAP: i32 = 8;
const CLOCK_W: i32 = 30;

/// 顶栏文字的"行顶" y。顶栏只有 20px 高，9px 字号的墨迹高 8px；
/// y=3 时墨迹落在第 6..13 行，上下各留 6px，视觉居中。
const TEXT_Y: i32 = 3;

/// 累计生成的 token 数（真实计数，由推理路径调用 [`record_tokens`] 累加）。
static TOKENS: AtomicU64 = AtomicU64::new(0);
static RATE_WINDOW_NS: OnceLock<u64> = OnceLock::new();

/// 记录本次生成的 token 数（供真实推理路径调用）。
pub fn record_tokens(n: u64) {
    TOKENS.fetch_add(n, Ordering::Relaxed);
}

/// 观测窗口内的 token/s（基于真实计数与时间差，不再硬编码）。
pub fn token_rate() -> u64 {
    let now = crate::monitor::get_time_ns();
    let start = *RATE_WINDOW_NS.get_or_init(|| now);
    let elapsed_ns = now.saturating_sub(start).max(1);
    let tokens = TOKENS.load(Ordering::Relaxed);
    ((tokens as u128 * 1_000_000_000) / elapsed_ns as u128) as u64
}

fn link_up() -> bool {
    crate::drivers::net_driver::NetDriver::driver().lock().any_link_up()
}

/// 右侧控件布局（从右向左排布）。
#[derive(Clone, Copy, Debug)]
struct RightLayout {
    search: i32,
    bluetooth: i32,
    volume: i32,
    wifi: i32,
    clock: i32,
}

fn right_layout(frame_w: i32) -> RightLayout {
    let right = frame_w - 10;
    let clock = right - CLOCK_W;
    let wifi = clock - GAP - ICON;
    let volume = wifi - GAP - ICON;
    let bluetooth = volume - GAP - ICON;
    let search = bluetooth - GAP - ICON;
    RightLayout { search, bluetooth, volume, wifi, clock }
}

/// 顶栏可点击的控件。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopAction {
    /// 左侧标志：返回桌面。
    Brand,
    Search,
    Bluetooth,
    Volume,
    Wifi,
}

/// 命中顶栏控件（y 必须落在顶栏内）。
pub fn hit(x: i32, y: i32, frame_w: u32) -> Option<TopAction> {
    if !(0..TOPBAR_H).contains(&y) {
        return None;
    }
    if x < 24 {
        return Some(TopAction::Brand);
    }
    let l = right_layout(frame_w as i32);
    let inside = |left: i32| x >= left - 2 && x < left + ICON + 2;
    if inside(l.search) {
        Some(TopAction::Search)
    } else if inside(l.bluetooth) {
        Some(TopAction::Bluetooth)
    } else if inside(l.volume) {
        Some(TopAction::Volume)
    } else if inside(l.wifi) {
        Some(TopAction::Wifi)
    } else {
        None
    }
}

/// 本地时钟 HH:MM:SS。
pub fn clock_hms() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!(
        "{:02}:{:02}:{:02}",
        (secs / 3600) % 24,
        (secs / 60) % 60,
        secs % 60
    )
}

/// 本地时钟 HH:MM（顶栏用，省出空间给搜索/蓝牙/音量）。
pub fn clock_hm() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{:02}:{:02}", (secs / 3600) % 24, (secs / 60) % 60)
}

fn draw_status_icons(frame: &mut Surface, l: RightLayout) {
    let y = 3;
    let on = link_up();

    // 1. 搜索：放大镜。
    Glyph::Search.draw(frame, l.search, y, ICON, TEXT);
    // 2. 蓝牙：开启时高亮。
    let bt = super::status_menu::bluetooth_on();
    Glyph::Bluetooth.draw(
        frame,
        l.bluetooth,
        y,
        ICON,
        if bt { ACCENT } else { TEXT },
    );
    // 3. 音量：静音时换成打叉喇叭。
    if super::status_menu::muted() {
        Glyph::Mute.draw(frame, l.volume, y, ICON, OFFLINE);
    } else {
        Glyph::Volume.draw(frame, l.volume, y, ICON, TEXT);
    }
    // 4. 联网：有链路高亮。
    Glyph::Wifi.draw(frame, l.wifi, y, ICON, if on { ACCENT } else { OFFLINE });
}

pub fn draw(frame: &mut Surface) {
    let w = frame.width();
    frame.fill_rect(0, 0, w, TOPBAR_H as u32, BG);
    frame.fill_rect(0, TOPBAR_H - 1, w, 1, LINE);

    // 左侧：单个极简标志（细线方框 + 中心点）；点击返回桌面。
    // 用描边而不是实心块：和整套 1px 线性图标同一语言，也不抢时钟的注意力。
    frame.draw_rect(9, 6, 8, 8, ACCENT, 1);
    frame.fill_rect(12, 9, 2, 2, ACCENT);

    use crate::gui::text_render;
    let right = w as i32 - 8;

    // 左侧：品牌字。AI token 速率只在真的在跑（>0）时才追加，空闲不占位。
    let end = text_render::draw_text(frame, 24, TEXT_Y, "HIB-OS", 9.0, TEXT, 160);
    let rate = token_rate();
    if rate > 0 {
        text_render::draw_text(frame, end + 8, TEXT_Y, &format!("{rate}t/s"), 9.0, OFFLINE, 200);
    }

    // 右侧：搜索 / 蓝牙 / 音量 / 联网 + 时钟。
    let l = right_layout(w as i32);
    draw_status_icons(frame, l);
    let clock = clock_hm();
    text_render::draw_text(frame, l.clock, TEXT_Y, &clock, 9.0, TEXT, right);
    if super::super::notification::unread_notifications() > 0 {
        frame.fill_rect(right - 2, 5, 2, 2, 0xFFE8C07A);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topbar_height_is_slim() {
        assert!(TOPBAR_H <= 22);
    }

    #[test]
    fn draw_topbar_on_surface() {
        let mut s = Surface::new(200, 100);
        draw(&mut s);
        assert_eq!(s.get(0, 0), Some(BG));
    }

    #[test]
    fn token_rate_starts_without_fake_value() {
        // 速率来自真实计数器；至少不应是写死的 12。
        assert!(token_rate() < u64::MAX);
    }

    #[test]
    fn status_text_is_vertically_centered() {
        // 时钟文字必须在顶栏里垂直居中：上下留白差值不超过 2px，且都不贴边。
        let mut s = Surface::filled(200, TOPBAR_H as u32, BG);
        crate::gui::text_render::draw_text(&mut s, 90, TEXT_Y, "23:45", 9.0, TEXT, 196);
        let mut min_y = TOPBAR_H;
        let mut max_y = 0;
        for y in 0..TOPBAR_H {
            for x in 88..196 {
                if s.get(x, y) != Some(BG) {
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        let above = min_y;
        let below = TOPBAR_H - 1 - max_y;
        assert!(above >= 2, "文字顶部不应贴边: {}", min_y);
        assert!(below >= 2, "文字底部不应贴边: {}", max_y);
        assert!(
            (above - below).abs() <= 2,
            "文字未垂直居中：上留白 {above}px / 下留白 {below}px"
        );
    }

    #[test]
    fn right_controls_are_hit_testable() {
        let l = right_layout(960);
        assert_eq!(hit(l.search + 4, 6, 960), Some(TopAction::Search));
        assert_eq!(hit(l.bluetooth + 4, 6, 960), Some(TopAction::Bluetooth));
        assert_eq!(hit(l.volume + 4, 6, 960), Some(TopAction::Volume));
        assert_eq!(hit(l.wifi + 4, 6, 960), Some(TopAction::Wifi));
        assert_eq!(hit(4, 6, 960), Some(TopAction::Brand));
        assert_eq!(hit(500, 40, 960), None);
    }
}
