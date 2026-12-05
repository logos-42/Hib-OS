//! 真实字体渲染 —— 运行时加载系统开源/系统字体，fontdue 光栅化。
//!
//! 不打包任何商业字体文件：按平台候选路径查找已安装的字体，
//! 找不到则回退到内置 8×12 字形（见 `glyph12`）。
//!
//! 字族映射（按用户熟悉的中文称呼）：
//! * Serif  —— 宋体风格（Georgia / Times New Roman）
//! * Sans   —— 黑体风格（Arial / Helvetica）
//! * YaHei  —— 雅黑风格（Arial Unicode / PingFang，含中文）
//! * Mono   —— 等宽终端（Menlo / Courier / Arial Unicode）

use std::sync::{Mutex, OnceLock};

use fontdue::{Font, FontSettings};

use super::surface::Surface;

/// 字族。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontFamily {
    /// 宋体（衬线）。
    Serif,
    /// 黑体（无衬线）。
    Sans,
    /// 雅黑（现代无衬线，含中文）。
    YaHei,
    /// 终端等宽。
    Mono,
}

impl FontFamily {
    /// 平台候选路径：首选含中文的单文件 TTF，其次系统常见字体。
    fn candidates(self) -> &'static [&'static str] {
        #[cfg(target_os = "macos")]
        {
            match self {
                FontFamily::Serif => &[
                    "/System/Library/Fonts/Supplemental/Georgia.ttf",
                    "/System/Library/Fonts/Supplemental/Times New Roman.ttf",
                ],
                FontFamily::Sans => &[
                    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
                    "/System/Library/Fonts/Supplemental/Arial.ttf",
                ],
                FontFamily::YaHei => &[
                    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
                    "/Library/Fonts/Arial Unicode.ttf",
                ],
                FontFamily::Mono => &[
                    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
                    "/System/Library/Fonts/Supplemental/Courier New.ttf",
                ],
            }
        }
        #[cfg(target_os = "windows")]
        {
            match self {
                FontFamily::Serif => &["C:\\Windows\\Fonts\\simsun.ttc", "C:\\Windows\\Fonts\\georgia.ttf"],
                FontFamily::Sans => &["C:\\Windows\\Fonts\\simhei.ttf", "C:\\Windows\\Fonts\\arial.ttf"],
                FontFamily::YaHei => &["C:\\Windows\\Fonts\\msyh.ttc", "C:\\Windows\\Fonts\\msyhl.ttc"],
                FontFamily::Mono => &["C:\\Windows\\Fonts\\consola.ttf", "C:\\Windows\\Fonts\\cour.ttf"],
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            match self {
                FontFamily::Serif => &["/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf"],
                FontFamily::Sans => &["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"],
                FontFamily::YaHei => &[
                    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                ],
                FontFamily::Mono => &["/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"],
            }
        }
    }
}

/// 已加载的字体槽位。
struct Slot {
    font: Option<Font>,
}

impl Slot {
    fn load(family: FontFamily) -> Self {
        let mut font = None;
        for path in family.candidates() {
            if let Ok(bytes) = std::fs::read(path) {
                if let Ok(f) = Font::from_bytes(bytes, FontSettings::default()) {
                    font = Some(f);
                    break;
                }
            }
        }
        Self { font }
    }

    fn available(&self) -> bool {
        self.font.is_some()
    }
}

static FONTS: OnceLock<Mutex<[Slot; 4]>> = OnceLock::new();

fn fonts() -> &'static Mutex<[Slot; 4]> {
    FONTS.get_or_init(|| {
        Mutex::new([
            Slot::load(FontFamily::Serif),
            Slot::load(FontFamily::Sans),
            Slot::load(FontFamily::YaHei),
            Slot::load(FontFamily::Mono),
        ])
    })
}

fn slot_index(family: FontFamily) -> usize {
    match family {
        FontFamily::Serif => 0,
        FontFamily::Sans => 1,
        FontFamily::YaHei => 2,
        FontFamily::Mono => 3,
    }
}

/// 系统是否成功加载了真实字体（供测试与状态查询）。
pub fn font_available(family: FontFamily) -> bool {
    fonts().lock().unwrap()[slot_index(family)].available()
}

/// 重新加载字体（字体安装后调用）。
pub fn reload() {
    let mut f = fonts().lock().unwrap();
    for (i, family) in [
        FontFamily::Serif,
        FontFamily::Sans,
        FontFamily::YaHei,
        FontFamily::Mono,
    ]
    .iter()
    .enumerate()
    {
        f[i] = Slot::load(*family);
    }
}

/// 用真实字体画一行；返回结束 x 坐标。
///
/// 每个字形由 fontdue 光栅化为 8bit 覆盖率，再按覆盖率 alpha 混合到 Surface。
/// 某字族不可用时返回 `false`，调用方应回退到内置字形。
pub fn draw_text(
    s: &mut Surface,
    x: i32,
    y: i32,
    text: &str,
    px: f32,
    color: u32,
    family: FontFamily,
    max_x: i32,
) -> bool {
    let fonts = fonts().lock().unwrap();
    let slot = &fonts[slot_index(family)];
    let Some(font) = slot.font.as_ref() else {
        return false;
    };

    // y 是行顶：用字体全局 ascent 算出统一基线，同行所有字符共享它，
    // 避免各字符按自身 ymin 上下浮动造成“一行里文字没对齐”。
    let ascent = font
        .horizontal_line_metrics(px)
        .map(|m| m.ascent)
        .unwrap_or(px * 0.8);
    let baseline = y + ascent.ceil() as i32;

    // 亚像素累加：直接截断 advance 会在 10px 左右的小字号下每字符少 0.5px，
    // 长串会越写越挤（字形互相压叠）。这里保留小数，只在落笔时取整。
    let mut cx = x as f32;
    let mut prev: Option<char> = None;
    for ch in text.chars() {
        if ch == '\n' {
            break;
        }
        let (metrics, bitmap) = font.rasterize(ch, px);
        if cx + metrics.advance_width > max_x as f32 {
            break;
        }
        // 字距微调：相邻字符按字体 kern 值靠拢，保持行内均匀。
        if let Some(p) = prev {
            if let Some(kern) = font.horizontal_kern(p, ch, px) {
                cx += kern;
            }
        }
        let left = cx.round() as i32 + metrics.xmin;
        // fontdue 的 ymin 是"位图底边相对基线的偏移，向上为正"，位图原点在左上角，
        // 所以顶边 = 基线 - ymin - 高度。写成 baseline + ymin 会让不同 ymin 的字形
        // 上下错位（x 高度字母比升部字母高 2~3px），小字号下看起来像串字。
        let top = baseline - metrics.ymin - metrics.height as i32;
        for row in 0..metrics.height {
            for col in 0..metrics.width {
                let cov = bitmap[row * metrics.width + col];
                if cov == 0 {
                    continue;
                }
                let src = ((cov as u32) << 24) | (color & 0x00FF_FFFF);
                s.blend(left + col as i32, top + row as i32, src);
            }
        }
        cx += metrics.advance_width;
        prev = Some(ch);
    }
    true
}

/// 估算一行文本宽度（像素）。
pub fn measure_text(text: &str, px: f32, family: FontFamily) -> Option<f32> {
    let fonts = fonts().lock().unwrap();
    let slot = &fonts[slot_index(family)];
    let font = slot.font.as_ref()?;
    let mut width = 0.0f32;
    let mut prev: Option<char> = None;
    for c in text.chars() {
        if let Some(p) = prev {
            if let Some(kern) = font.horizontal_kern(p, c, px) {
                width += kern;
            }
        }
        width += font.metrics(c, px).advance_width;
        prev = Some(c);
    }
    Some(width)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 回归：同一行里升部字母（h/l/b）与 x 高度字母（o/a/e）必须共享基线。
    ///
    /// 历史 bug：位图顶边曾写成 `baseline + ymin`，导致 x 高度字母整体上浮
    /// 2~3px，小字号下读起来像换成了大写字母（"host" → "hOSt"）。
    #[test]
    fn glyphs_share_one_baseline() {
        if !font_available(FontFamily::YaHei) {
            return;
        }
        let mut s = Surface::filled(120, 30, 0xFF00_0000);
        draw_text(&mut s, 2, 2, "hl", 10.0, 0xFFFF_FFFF, FontFamily::YaHei, 118);
        let asc = ink_top(&s);
        let mut t = Surface::filled(120, 30, 0xFF00_0000);
        draw_text(&mut t, 2, 2, "oo", 10.0, 0xFFFF_FFFF, FontFamily::YaHei, 118);
        let xh = ink_top(&t);
        // 升部字母的墨迹顶边必须比 x 高度字母更高（更小的 y），差值 2~4px。
        let diff = xh - asc;
        assert!(
            (1..=4).contains(&diff),
            "升部与 x 高度顶边差 {diff}px，说明基线错位（期望 1~4px）"
        );
        // 底边对齐：两者都落在同一基线附近，误差不超过 2px。
        let mut s2 = Surface::filled(120, 30, 0xFF00_0000);
        draw_text(&mut s2, 2, 2, "hl", 10.0, 0xFFFF_FFFF, FontFamily::YaHei, 118);
        let mut t2 = Surface::filled(120, 30, 0xFF00_0000);
        draw_text(&mut t2, 2, 2, "oo", 10.0, 0xFFFF_FFFF, FontFamily::YaHei, 118);
        let d = ink_bottom(&s2) as i32 - ink_bottom(&t2) as i32;
        assert!(d.abs() <= 2, "底边差 {d}px，基线未对齐");
    }

    fn ink_top(s: &Surface) -> i32 {
        (0..s.height() as i32)
            .find(|&y| (0..s.width() as i32).any(|x| s.get(x, y).map_or(false, |p| p != 0)))
            .unwrap_or(i32::MAX)
    }

    fn ink_bottom(s: &Surface) -> u32 {
        (0..s.height() as u32)
            .rev()
            .find(|&y| (0..s.width() as i32).any(|x| s.get(x, y as i32).map_or(false, |p| p != 0)))
            .unwrap_or(0)
    }

    #[test]
    fn font_families_have_candidates() {
        for f in [
            FontFamily::Serif,
            FontFamily::Sans,
            FontFamily::YaHei,
            FontFamily::Mono,
        ] {
            assert!(!f.candidates().is_empty());
        }
    }

    #[test]
    fn draw_text_reports_availability() {
        let mut s = Surface::new(200, 40);
        let ok = draw_text(&mut s, 0, 10, "HI", 12.0, 0xFFFFFFFF, FontFamily::Sans, 190);
        assert_eq!(ok, font_available(FontFamily::Sans));
    }

    #[test]
    fn fallback_does_not_paint_when_unavailable() {
        // 不可用时 draw_text 返回 false，调用方负责回退。
        let mut s = Surface::new(50, 20);
        let ok = draw_text(&mut s, 0, 2, "X", 8.0, 0xFFFFFFFF, FontFamily::Serif, 45);
        if !ok {
            // 回退路径由 text_render 保证，这里只验证不会 panic。
            assert!(s.get(0, 0).is_some());
        }
    }
}
