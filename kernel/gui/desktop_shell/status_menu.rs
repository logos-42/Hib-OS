//! 顶栏状态面板 —— 音量与蓝牙两个按钮的弹出控制面板。
//!
//! 面板状态（音量值、静音、蓝牙开关）保存在这里，顶栏图标、弹出面板与
//! 输入路由读取同一份状态；点击面板外部关闭面板，符合系统菜单栏习惯。

use std::cell::RefCell;

use super::super::surface::{palette, Rect, Surface};
use super::super::text_render;
use super::TOPBAR_H;

/// 当前展开的面板。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popup {
    None,
    Volume,
    Bluetooth,
}

#[derive(Debug)]
pub struct StatusState {
    pub popup: Popup,
    pub volume: u32,
    pub muted: bool,
    pub bluetooth: bool,
}

impl StatusState {
    fn new() -> Self {
        Self {
            popup: Popup::None,
            volume: 60,
            muted: false,
            bluetooth: false,
        }
    }
}

thread_local! {
    /// 状态面板是单线程桌面会话的瞬时状态（音量/蓝牙开关）。
    static STATUS: RefCell<StatusState> = RefCell::new(StatusState::new());
}

fn with<R>(f: impl FnOnce(&StatusState) -> R) -> R {
    STATUS.with(|s| f(&s.borrow()))
}

fn with_mut<R>(f: impl FnOnce(&mut StatusState) -> R) -> R {
    STATUS.with(|s| f(&mut s.borrow_mut()))
}

/// 打开/切换某个面板（再次点击同一按钮关闭）。
pub fn toggle(p: Popup) {
    with_mut(|s| {
        s.popup = if s.popup == p { Popup::None } else { p };
    });
}

pub fn close() {
    with_mut(|s| s.popup = Popup::None);
}

pub fn is_open() -> bool {
    with(|s| s.popup != Popup::None)
}

/// 当前音量（0-100）。
pub fn volume() -> u32 {
    with(|s| s.volume)
}

/// 顶栏音量图标是否显示静音态。
pub fn muted() -> bool {
    with(|s| s.muted || s.volume == 0)
}

/// 蓝牙是否开启。
pub fn bluetooth_on() -> bool {
    with(|s| s.bluetooth)
}

// ── 几何 ────────────────────────────────────────────────────────────────────

pub const PANEL_W: i32 = 232;
pub const PANEL_H: i32 = 108;
const PAD: i32 = 14;
const TRACK_W: i32 = PANEL_W - PAD * 2;
const TRACK_H: i32 = 6;

/// 面板矩形：贴在顶栏右下方。
pub fn panel_rect(frame_w: u32) -> Rect {
    Rect::new(
        frame_w as i32 - PANEL_W - 10,
        TOPBAR_H + 6,
        PANEL_W as u32,
        PANEL_H as u32,
    )
}

fn track_rect(fw: u32) -> Rect {
    let p = panel_rect(fw);
    Rect::new(p.x + PAD, p.y + 52, TRACK_W as u32, TRACK_H as u32)
}

fn mute_rect(fw: u32) -> Rect {
    let p = panel_rect(fw);
    Rect::new(p.x + PAD, p.y + 72, 96, 22)
}

fn bt_switch_rect(fw: u32) -> Rect {
    let p = panel_rect(fw);
    Rect::new(p.x + PANEL_W - PAD - 42, p.y + 14, 42, 20)
}

/// 面板命中结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// 点在面板外：关闭面板。
    Close,
    /// 点在面板内但没有命中控件。
    Inside,
    ToggleMute,
    SetVolume(u32),
    ToggleBluetooth,
}

/// 命中状态面板（未展开时返回 None）。
pub fn hit(x: i32, y: i32, frame_w: u32) -> Option<Hit> {
    let popup = with(|s| s.popup);
    if popup == Popup::None {
        return None;
    }
    let p = panel_rect(frame_w);
    if !p.contains(x, y) {
        return Some(Hit::Close);
    }
    match popup {
        Popup::Volume => {
            if mute_rect(frame_w).contains(x, y) {
                return Some(Hit::ToggleMute);
            }
            let t = track_rect(frame_w);
            // 轨道上下各放宽 8px，方便点中细轨道。
            if x >= t.x && x < t.right() && y >= t.y - 8 && y <= t.bottom() + 8 {
                let pct = ((x - t.x) as f32 / t.w.max(1) as f32 * 100.0).round() as u32;
                return Some(Hit::SetVolume(pct.min(100)));
            }
            Some(Hit::Inside)
        }
        Popup::Bluetooth => {
            if bt_switch_rect(frame_w).contains(x, y) {
                return Some(Hit::ToggleBluetooth);
            }
            Some(Hit::Inside)
        }
        Popup::None => None,
    }
}

/// 应用一次命中。
pub fn apply(hit: Hit) {
    with_mut(|s| match hit {
        Hit::Close => s.popup = Popup::None,
        Hit::Inside => {}
        Hit::ToggleMute => {
            s.muted = !s.muted;
            if !s.muted && s.volume == 0 {
                s.volume = 40;
            }
        }
        Hit::SetVolume(v) => {
            s.volume = v.min(100);
            s.muted = false;
        }
        Hit::ToggleBluetooth => s.bluetooth = !s.bluetooth,
    });
}

/// 画状态面板。
pub fn draw(frame: &mut Surface) {
    let popup = with(|s| s.popup);
    if popup == Popup::None {
        return;
    }
    let (volume, muted, bt) = with(|s| (s.volume, s.muted, s.bluetooth));
    let fw = frame.width();
    let p = panel_rect(fw);

    // 阴影 + 面板 + 边框。
    frame.fill_round_rect(Rect::new(p.x + 3, p.y + 4, p.w, p.h), 12, 0x66101018);
    frame.fill_round_rect(p, 12, palette::MANTLE);
    frame.draw_rect(p.x, p.y, p.w, p.h, palette::SURFACE1, 1);
    frame.fill_rect(p.x + 12, p.y, p.w.saturating_sub(24), 2, text_render::ACCENT);

    match popup {
        Popup::Volume => {
            text_render::draw_text(frame, p.x + PAD, p.y + 12, "SOUND", 11.0, palette::TEXT, p.right());
            let pct = if muted { "MUTE".to_string() } else { format!("{}%", volume) };
            let pw = text_render::measure_width(&pct, 11) as i32;
            text_render::draw_text(
                frame,
                p.right() - PAD - pw,
                p.y + 12,
                &pct,
                11.0,
                if muted { palette::RED } else { palette::SUBTEXT0 },
                p.right(),
            );
            // 轨道。
            let t = track_rect(fw);
            frame.fill_round_rect(t, 3, palette::SURFACE0);
            let filled = if muted { 0 } else { t.w * volume / 100 };
            if filled > 0 {
                frame.fill_round_rect(Rect::new(t.x, t.y, filled, t.h), 3, text_render::ACCENT);
            }
            let knob_x = t.x + (t.w as i32 * volume as i32 / 100).clamp(0, t.w as i32);
            frame.fill_circle(knob_x, t.y + t.h as i32 / 2, 5, palette::TEXT);
            // 静音按钮。
            let m = mute_rect(fw);
            frame.fill_round_rect(m, 6, palette::SURFACE0);
            let label = if muted { "UNMUTE" } else { "MUTE" };
            text_render::draw_text(
                frame,
                m.x + 10,
                m.y + 5,
                label,
                10.0,
                if muted { text_render::ACCENT } else { palette::SUBTEXT0 },
                m.right(),
            );
            text_render::draw_text(
                frame,
                m.x + 58,
                m.y + 5,
                "CLICK TRACK",
                9.0,
                palette::OVERLAY0,
                p.right() - PAD,
            );
        }
        Popup::Bluetooth => {
            text_render::draw_text(frame, p.x + PAD, p.y + 12, "BLUETOOTH", 11.0, palette::TEXT, p.right());
            // 开关。
            let sw = bt_switch_rect(fw);
            let on_color = if bt { palette::GREEN } else { palette::SURFACE1 };
            frame.fill_round_rect(sw, 10, on_color);
            let knob_x = if bt { sw.right() - 10 } else { sw.x + 10 };
            frame.fill_circle(knob_x, sw.y + sw.h as i32 / 2, 7, palette::TEXT);
            text_render::draw_text(
                frame,
                p.x + PAD,
                p.y + 44,
                if bt { "ON - DISCOVERABLE" } else { "OFF" },
                10.0,
                if bt { palette::GREEN } else { palette::OVERLAY0 },
                p.right(),
            );
            text_render::draw_text(
                frame,
                p.x + PAD,
                p.y + 66,
                "NO PAIRED DEVICES",
                10.0,
                palette::OVERLAY0,
                p.right(),
            );
            text_render::draw_text(
                frame,
                p.x + PAD,
                p.y + 84,
                "CLICK THE SWITCH TO TOGGLE",
                9.0,
                palette::OVERLAY0,
                p.right(),
            );
        }
        Popup::None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reset() {
        close();
        with_mut(|s| {
            s.volume = 60;
            s.muted = false;
            s.bluetooth = false;
        });
    }

    #[test]
    fn volume_track_maps_click_to_percent() {
        reset();
        toggle(Popup::Volume);
        let t = track_rect(960);
        assert_eq!(hit(t.x, t.y + 2, 960), Some(Hit::SetVolume(0)));
        assert_eq!(hit(t.x + t.w as i32 / 2, t.y + 2, 960), Some(Hit::SetVolume(50)));
        assert_eq!(hit(t.right() - 1, t.y + 2, 960), Some(Hit::SetVolume(100)));
        reset();
    }

    #[test]
    fn apply_updates_real_state() {
        reset();
        apply(Hit::SetVolume(25));
        assert_eq!(volume(), 25);
        apply(Hit::ToggleMute);
        assert!(muted());
        apply(Hit::ToggleMute);
        assert!(!muted());
        apply(Hit::ToggleBluetooth);
        assert!(bluetooth_on());
        reset();
    }

    #[test]
    fn click_outside_closes_panel() {
        reset();
        toggle(Popup::Bluetooth);
        assert_eq!(hit(4, 400, 960), Some(Hit::Close));
        apply(Hit::Close);
        assert!(!is_open());
    }
}
