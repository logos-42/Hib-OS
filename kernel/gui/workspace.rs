//! 全屏工作区 —— 每打开一个新工作区，从桌面展开一扇占据全屏的页面。
//!
//! 工作区是「语义页面」而不是桌面里的小窗口：它覆盖整个画布，顶栏仍保留；
//! 通过 Esc / 顶部下滑 / 左上图标返回桌面；左右滑动或 ⌘Tab 在页面间切换。
//!
//! 页面内容来自真实内核数据（Agent 状态 / 权限 / 文件系统 / 系统监控），
//! 且全部用 ASCII 短标签渲染 —— 位图字体只覆盖 ASCII，中文标签会显示成方块。

use std::sync::{Mutex, OnceLock};

use super::intent::{Intent, PageKind};
use super::surface::{Rect, Surface};
use super::text_render;

#[derive(Clone, Debug)]
pub struct Workspace {
    pub kind: PageKind,
    pub fullscreen: bool,
    pub bounds: (i32, i32, u32, u32),
}

#[derive(Debug)]
pub struct WorkspaceManager {
    pub pages: Vec<Workspace>,
    pub current: Option<usize>,
}

impl WorkspaceManager {
    pub fn new() -> Self {
        Self { pages: Vec::new(), current: None }
    }

    pub fn open(&mut self, kind: PageKind, width: u32, height: u32) -> usize {
        let page = Workspace { kind, fullscreen: true, bounds: (0, 0, width, height) };
        self.pages.push(page);
        self.current = Some(self.pages.len() - 1);
        self.current.unwrap()
    }

    pub fn current(&self) -> Option<&Workspace> {
        self.current.and_then(|i| self.pages.get(i))
    }

    pub fn current_kind(&self) -> Option<PageKind> {
        self.current().map(|w| w.kind)
    }

    pub fn handle_intent(&mut self, intent: Intent) -> bool {
        match intent {
            Intent::ReturnDesktop => {
                self.current = None;
                true
            }
            Intent::NextPage if self.current.is_some() && !self.pages.is_empty() => {
                self.current = Some((self.current.unwrap() + 1) % self.pages.len());
                true
            }
            Intent::PrevPage if self.current.is_some() && !self.pages.is_empty() => {
                let len = self.pages.len();
                self.current = Some((self.current.unwrap() + len - 1) % len);
                true
            }
            Intent::OpenPage(kind) => {
                self.open(kind, 960, 600);
                true
            }
            _ => false,
        }
    }

    /// 把当前全屏页面绘制到帧缓冲（在窗口层之上、外壳之下）。
    ///
    /// 版式固定为四段：页头（标题 / 一句话定位 / 快捷键提示）→ 强调线 →
    /// 内容卡片 → 卡片内的真实数据。卡片的存在让"内容很少"的页面（设置、
    /// 备忘录）也有明确的视觉边界，不会漂在空画布上。
    pub fn draw(&self, frame: &mut Surface) {
        let Some(page) = self.current() else {
            return;
        };
        let w = frame.width() as i32;
        let h = frame.height() as i32;

        // 页面底色：比桌面更深一档，页面展开时"盖住"壁纸而不是透出来。
        frame.fill_rect(0, 0, frame.width(), frame.height(), PAGE_BG);

        // 1) 页头。
        text_render::draw_text(frame, PAD_X, 26, page.kind.label_en(), 20.0, text_render::FG, w - PAD_X);
        text_render::draw_text(
            frame,
            PAD_X,
            56,
            page.kind.tagline(),
            10.0,
            MUTED,
            w - PAD_X * 2 - 210,
        );
        let hint = "ESC desktop    Left/Right page    Cmd+K commands";
        let hw = text_render::measure(hint, 9.0);
        text_render::draw_text(frame, w - PAD_X - hw, 56, hint, 9.0, MUTED, w - PAD_X);
        frame.fill_rect(PAD_X, 74, 140, 2, text_render::ACCENT);

        // 2) 内容卡片：高度跟着内容走。
        //    固定满高会让"只有一两行"的页面（设置 / 文件）出现一大片死白，
        //    看起来像渲染没跑完；卡片收紧后空白落在页面底色上，读作留白。
        let lines = page_lines(page.kind);
        let avail = (h - CARD_TOP - PAGE_FOOT - super::desktop_shell::DOCK_H).max(120);
        let card_h = content_height(page.kind, lines.len()).min(avail).max(120);
        let card = Rect::new(PAD_X, CARD_TOP, (w - PAD_X * 2).max(200) as u32, card_h as u32);
        frame.fill_round_rect(card, 10, CARD_BG);
        frame.draw_rect(card.x, card.y, card.w, card.h, CARD_LINE, 1);

        // 3) 内容。
        if page.kind == PageKind::Calendar {
            draw_calendar(frame, card);
        } else {
            let left = card.x + 20;
            let value_x = card.x + 232;
            let max_y = card.bottom() - 12;
            let mut y = card.y + 18;
            for line in &lines {
                if y + 14 > max_y {
                    break;
                }
                if !line.is_empty() {
                    // `\t` 表示"标签 + 数值"两列：比例字体下用空格对齐会歪，
                    // 数值必须画在固定 x 上。
                    match line.split_once('\t') {
                        Some((key, value)) => {
                            text_render::draw_text(frame, left, y, key, 12.0, MUTED, value_x - 8);
                            text_render::draw_text(frame, value_x, y, value, 12.0, BODY, card.right() - 12);
                        }
                        None => {
                            text_render::draw_text(frame, left, y, line, 12.0, BODY, card.right() - 12);
                        }
                    }
                }
                y += 19;
            }
        }

        // 4) 页脚状态条：给页面一个视觉下边界，同时报出本页行数。
        draw_page_footer(frame, page.kind, lines.len());
    }
}

/// 内容卡片需要多高（含上下内边距），只用来决定卡片边界，不参与绘制。
fn content_height(kind: PageKind, line_count: usize) -> i32 {
    if kind == PageKind::Calendar {
        let (first_weekday, dim, _) = month_layout();
        let rows = (first_weekday as i32 + dim as i32 + 6) / 7;
        // 16(标题) + 30(星期表头) + 24(首行日期) + rows*28 + 8(下边距)
        16 + 30 + 24 + rows * 28 + 8
    } else {
        // 18(上内边距) + 每行 19px（末行不额外补行距）+ 12(下内边距)
        18 + (line_count as i32 * 19 - 5).max(19) + 12
    }
}

/// 页脚分隔线的 y：必须整条落在 Dock 之上。
/// Dock 是浮层，压住页脚会像画歪了。
fn page_footer_base(h: i32) -> i32 {
    h - PAGE_FOOT - super::desktop_shell::DOCK_H
}

/// 页脚：左侧页面名，右侧行数，中间一条细分隔线。
fn draw_page_footer(frame: &mut Surface, kind: PageKind, rows: usize) {
    let w = frame.width() as i32;
    let h = frame.height() as i32;
    let base = page_footer_base(h);
    let y = base + 6;
    frame.fill_rect(PAD_X, base, (w - PAD_X * 2) as u32, 1, CARD_LINE);
    text_render::draw_text(frame, PAD_X, y, kind.label_en(), 9.0, MUTED, w / 2);
    let right = format!("{} rows    HIB-OS", rows);
    let rw = text_render::measure(&right, 9.0);
    text_render::draw_text(frame, w - PAD_X - rw, y, &right, 9.0, MUTED, w - PAD_X);
}

/// 当月网格元数据：(当月 1 号是周几, 当月天数, 今天)。
fn month_layout() -> (u32, u32, u32) {
    let (y, m, d, _) = today();
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|v| v.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let first_weekday = ((days - (d as i64 - 1) + 4).rem_euclid(7)) as u32;
    (first_weekday, days_in_month(y, m), d)
}

/// 日历：按固定列宽排版的真实月历。
///
/// 不能用"空格对齐的文本行"——正文字体是比例字体，`1` 和 `MO` 宽度不同，
/// 空格撑出来的列会歪。这里每个日期都画在 `col_w` 的固定列中心上。
fn draw_calendar(frame: &mut Surface, card: Rect) {
    let (y, m, d, _) = today();
    let (first_weekday, dim, _) = month_layout();
    let x0 = card.x + 20;
    let y0 = card.y + 16;
    let col_w = 36;
    let box_w = 26;

    let title = format!("{} {}", MONTHS[(m - 1) as usize], y);
    text_render::draw_text(frame, x0, y0, &title, 14.0, text_render::FG, card.right() - 12);
    let stamp = format!("TODAY  {:04}-{:02}-{:02}", y, m, d);
    let sw = text_render::measure(&stamp, 9.0);
    text_render::draw_text(frame, card.right() - 20 - sw, y0 + 4, &stamp, 9.0, MUTED, card.right() - 12);

    // 星期表头：与日期共用同一组列中心。
    let names = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"];
    let hy = y0 + 30;
    for (i, n) in names.iter().enumerate() {
        let cx = x0 + i as i32 * col_w + box_w / 2;
        let nw = text_render::measure(n, 9.0);
        text_render::draw_text(frame, cx - nw / 2, hy, n, 9.0, MUTED, card.right() - 12);
    }
    frame.fill_rect(x0, hy + 16, (col_w * 7) as u32, 1, CARD_LINE);

    // 日期格。
    let mut cell = first_weekday as i32;
    let mut row = 0;
    for day in 1..=dim {
        let cx = x0 + cell * col_w + box_w / 2;
        let cy = hy + 24 + row * 28;
        let is_today = day == d;
        if is_today {
            frame.fill_round_rect(Rect::new(cx - box_w / 2, cy - 4, box_w as u32, 20), 7, TODAY_BG);
        }
        let label = format!("{}", day);
        let tw = text_render::measure(&label, 11.0);
        text_render::draw_text(
            frame,
            cx - tw / 2,
            cy,
            &label,
            11.0,
            if is_today { text_render::ACCENT } else { BODY },
            card.right() - 8,
        );
        cell += 1;
        if cell == 7 {
            cell = 0;
            row += 1;
        }
    }
}

/// 按页面类型收集真实内核数据，返回可直接渲染的 ASCII 行。
fn page_lines(kind: PageKind) -> Vec<String> {
    match kind {
        PageKind::Conversation => {
            let mut lines = vec![
                "palette\tCmd+K".to_string(),
                String::new(),
                "Type a request; Enter runs it.".to_string(),
                "Every request becomes an auditable act, never a shell string.".to_string(),
                String::new(),
                "TRY SAYING".to_string(),
                "  open tasks".to_string(),
                "  show permissions".to_string(),
                "  update status".to_string(),
                "  back to desktop".to_string(),
                String::new(),
            ];
            // 活动流：真实系统事件，而不是写死的示例。
            let recent = super::notification::recent(6);
            lines.push(format!("ACTIVITY\t{}", recent.len()));
            if recent.is_empty() {
                lines.push("  nothing yet".to_string());
            }
            for n in &recent {
                let hm = {
                    let secs = n.timestamp;
                    format!("{:02}:{:02}", (secs / 3600) % 24, (secs / 60) % 60)
                };
                lines.push(format!("  {}  {}  {}", hm, n.r#type.label(), n.title));
            }
            lines
        }
        PageKind::Tasks => {
            use crate::ai_os::agent_proc::{agents, AgentPcbState};
            let t = agents().lock().unwrap_or_else(|e| e.into_inner());
            let total = t.iter().count();
            let ready = t.state_count(AgentPcbState::Ready);
            let running = t.state_count(AgentPcbState::Running);
            let blocked = t.state_count(AgentPcbState::Blocked);
            let mut lines = vec![
                format!("agents\t{}", total),
                format!("ready\t{}", ready),
                format!("running\t{}", running),
                format!("waiting\t{}", blocked),
            ];
            if total == 0 {
                lines.push(String::new());
                lines.push("No agent processes yet - ask CHAT to start one.".to_string());
            }
            lines
        }
        PageKind::Permission => {
            let pm = crate::permission::permission_manager()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let agents = pm.list_agents();
            let pending = super::notification::unread_notifications();
            vec![
                format!("agents with permissions\t{}", agents.len()),
                format!("notifications waiting\t{}", pending),
                String::new(),
                "High-risk actions always ask for your approval.".to_string(),
            ]
        }
        PageKind::Files => {
            let mut lines: Vec<String> = Vec::new();
            // 1) 真实 VFS 根目录。冷启动时根为空，如实说明而不是留白。
            match crate::fs::vfs::list_dir("/") {
                Ok(entries) if !entries.is_empty() => {
                    let dirs = entries.iter().filter(|(_, _, d)| *d).count();
                    lines.push(format!(
                        "VFS    {} entries   {} dirs / {} files",
                        entries.len(),
                        dirs,
                        entries.len() - dirs
                    ));
                    for (name, _ino, is_dir) in entries.iter().take(10) {
                        lines.push(format!("{}  {}", if *is_dir { "DIR " } else { "FILE" }, name));
                    }
                    if entries.len() > 10 {
                        lines.push(format!("... {} more", entries.len() - 10));
                    }
                }
                _ => lines.push("VFS    empty (cold boot)".to_string()),
            }

            // 2) AI 生成的 app：这是 Hib-OS 里"文件"的主要来源，必须能在这里看到。
            let apps = crate::ai_factory::list_manifests();
            lines.push(String::new());
            lines.push(format!("AI APPS   {}", apps.len()));
            for m in apps.iter().take(10) {
                let how = if m.fallback { "template" } else { "wasm" };
                lines.push(format!("{}   {}   {}", how, m.name, m.kind));
            }
            if apps.is_empty() {
                lines.push("(none yet - ask CHAT to build an app)".to_string());
            }
            lines
        }
        PageKind::Observation => {
            let s = crate::monitor::get_stats();
            let up_s = s.system_uptime_ns / 1_000_000_000;
            vec![
                format!("uptime\t{}s", up_s),
                format!("tokens live\t{}", s.active_tokens),
                format!("tasks done\t{}", s.total_tasks_completed),
                format!("tasks failed\t{}", s.total_tasks_failed),
            ]
        }
        PageKind::Settings => vec![
            "Appearance: minimal, dark.".to_string(),
            "Dock: launchpad + apps, always visible (auto-hide optional).".to_string(),
            "Top bar: search, bluetooth, volume, network, clock.".to_string(),
            "Trash sits in the bottom-right corner of the desktop.".to_string(),
        ],
        PageKind::Help => vec![
            "Click a Dock icon to open a full-screen page.".to_string(),
            "Esc or the top-left icon returns to the desktop.".to_string(),
            "Swipe left/right or Cmd+Tab to switch pages.".to_string(),
        ],
        PageKind::Advanced => vec![
            "Advanced tools live here, not on the main screen.".to_string(),
            "Press Cmd+K for the command palette.".to_string(),
        ],
        PageKind::Calendar => {
            let (fw, dim, d) = month_layout();
            vec![
                format!("first weekday  {}", fw),
                format!("days           {}", dim),
                format!("today          {}", d),
            ]
        }
        PageKind::Notes => {
            let notes = super::desktop_shell::notes_store::list();
            let mut lines = vec![format!("NOTES  {}", notes.len()), String::new()];
            if notes.is_empty() {
                lines.push("No notes yet.".to_string());
                lines.push("Open the NOTES app (Cmd+K, type notes) and press Enter;".to_string());
                lines.push("every line you enter shows up here.".to_string());
            } else {
                for (i, note) in notes.iter().rev().take(12).enumerate() {
                    lines.push(format!("{:>2}. {}", i + 1, note));
                }
                if notes.len() > 12 {
                    lines.push(format!("... {} older notes", notes.len() - 12));
                }
            }
            lines
        }
        PageKind::Books => {
            let mut books: Vec<String> = Vec::new();
            if let Ok(rd) = std::fs::read_dir("docs") {
                for entry in rd.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|s| s.to_str()) == Some("md") {
                        if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                            books.push(name.to_string());
                        }
                    }
                }
            }
            books.sort();
            let mut lines = vec![format!("LIBRARY  docs/  {} volumes", books.len()), String::new()];
            if books.is_empty() {
                lines.push("No books found.".to_string());
                lines.push("Add markdown files under docs/ to grow the library.".to_string());
            } else {
                for (i, name) in books.iter().take(12).enumerate() {
                    lines.push(format!("{:>2}  {}", i + 1, name));
                }
                if books.len() > 12 {
                    lines.push(format!("... {} more volumes", books.len() - 12));
                }
            }
            lines
        }
        PageKind::Trash => {
            let items = super::desktop_shell::trash::list();
            let mut lines = vec![format!("TRASH  {}", items.len()), String::new()];
            if items.is_empty() {
                lines.push("Trash is empty.".to_string());
                lines.push("Deleted files will appear here.".to_string());
            } else {
                for (i, name) in items.iter().rev().take(12).enumerate() {
                    lines.push(format!("{:>2}. {}", i + 1, name));
                }
                if items.len() > 12 {
                    lines.push(format!("... {} more items", items.len() - 12));
                }
            }
            lines
        }
    }
}

/// 把 Unix 天数换算成公历年月日（Howard Hinnant 的 civil_from_days）。
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year as i32, m as u32, d as u32)
}

/// 页面留白与配色（全屏页面统一使用，保证 7 个页面版式一致）。
const PAD_X: i32 = 40;
/// 页头下方卡片顶边，以及页脚预留高度。
const CARD_TOP: i32 = 92;
const PAGE_FOOT: i32 = 56;
const PAGE_BG: u32 = 0xFF14151D;
const CARD_BG: u32 = 0xFF1B1D27;
const CARD_LINE: u32 = 0xFF272B3A;
const MUTED: u32 = 0xFF8A90A6;
const BODY: u32 = 0xFFB9BCC4;
const TODAY_BG: u32 = 0xFF2A3350;

const MONTHS: [&str; 12] = [
    "JANUARY", "FEBRUARY", "MARCH", "APRIL", "MAY", "JUNE", "JULY", "AUGUST",
    "SEPTEMBER", "OCTOBER", "NOVEMBER", "DECEMBER",
];

/// 今天的 (年, 月, 日, 星期几)；星期 0 = 周日。
fn today() -> (i32, u32, u32, u32) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let weekday = (days + 4).rem_euclid(7) as u32; // 1970-01-01 是周四
    (y, m, d, weekday)
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        _ => 30,
    }
}

impl Default for WorkspaceManager {
    fn default() -> Self {
        Self::new()
    }
}

static WORKSPACES: OnceLock<Mutex<WorkspaceManager>> = OnceLock::new();

pub fn workspaces() -> &'static Mutex<WorkspaceManager> {
    WORKSPACES.get_or_init(|| Mutex::new(WorkspaceManager::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 全屏页面设计快照（默认忽略）。用法：
    /// `HIBOS_SHOT=/tmp/page.bmp HIBOS_PAGE=calendar cargo test --lib page_snapshot -- --ignored`
    #[test]
    #[ignore]
    fn page_snapshot() {
        let kind = match std::env::var("HIBOS_PAGE").unwrap_or_default().as_str() {
            "notes" => PageKind::Notes,
            "books" => PageKind::Books,
            "files" => PageKind::Files,
            "conversation" => PageKind::Conversation,
            "tasks" => PageKind::Tasks,
            "settings" => PageKind::Settings,
            _ => PageKind::Calendar,
        };
        {
            let mut m = workspaces().lock().unwrap();
            m.pages.clear();
            m.open(kind, 960, 600);
        }
        let path = std::env::var("HIBOS_SHOT").unwrap_or_else(|_| "page.bmp".into());
        let mut c = crate::gui::compositor::Compositor::new(960, 600);
        let frame = c.compose().clone();
        let n = crate::gui::bmp::save(&frame, &path).unwrap();
        println!("page {:?} {} bytes -> {}", kind, n, path);
        workspaces().lock().unwrap().current = None;
    }

    #[test]
    fn open_page_goes_fullscreen() {
        let mut mgr = WorkspaceManager::new();
        mgr.open(PageKind::Tasks, 960, 600);
        let page = mgr.current().unwrap();
        assert!(page.fullscreen);
        assert_eq!(page.bounds, (0, 0, 960, 600));
    }

    #[test]
    fn escape_returns_desktop() {
        let mut mgr = WorkspaceManager::new();
        mgr.open(PageKind::Tasks, 960, 600);
        assert!(mgr.handle_intent(Intent::ReturnDesktop));
        assert!(mgr.current().is_none());
    }

    #[test]
    fn next_prev_cycles_pages() {
        let mut mgr = WorkspaceManager::new();
        mgr.open(PageKind::Tasks, 960, 600);
        mgr.open(PageKind::Files, 960, 600);
        assert_eq!(mgr.current_kind(), Some(PageKind::Files));
        mgr.handle_intent(Intent::NextPage);
        assert_eq!(mgr.current_kind(), Some(PageKind::Tasks));
        mgr.handle_intent(Intent::PrevPage);
        assert_eq!(mgr.current_kind(), Some(PageKind::Files));
    }

    #[test]
    fn every_page_has_real_lines() {
        for kind in [
            PageKind::Conversation,
            PageKind::Tasks,
            PageKind::Permission,
            PageKind::Files,
            PageKind::Observation,
            PageKind::Settings,
            PageKind::Help,
            PageKind::Advanced,
            PageKind::Calendar,
            PageKind::Notes,
            PageKind::Books,
            PageKind::Trash,
        ] {
            let lines = page_lines(kind);
            assert!(!lines.is_empty(), "{:?} 应有内容", kind);
        }
    }

    #[test]
    fn calendar_grid_is_consistent() {
        let (first_weekday, dim, today_day) = month_layout();
        assert!(first_weekday < 7, "1 号的星期必须在 0..7");
        assert!((28..=31).contains(&dim), "当月天数异常: {dim}");
        assert!(today_day >= 1 && today_day <= dim, "今天必须落在当月");
        // 网格必须能完整容纳：起始偏移 + 天数 = 需要的格子数。
        let cells = first_weekday + dim;
        assert!(cells <= 37, "网格行数超过 6 行");
    }

    #[test]
    fn card_height_follows_content() {
        // 卡片高度必须随内容增长，而不是永远占满（否则短页面会留一大片死白）。
        let short = content_height(PageKind::Settings, 3);
        let long = content_height(PageKind::Settings, 12);
        assert!(long > short);
        assert_eq!(long - short, 9 * 19);
        // 日历按"起始偏移 + 天数"算行数，6 行月份比 5 行高。
        let cal = content_height(PageKind::Calendar, 0);
        assert!(cal >= 16 + 30 + 24 + 5 * 28, "日历至少 5 行: {cal}");
    }

    #[test]
    fn footer_stays_above_dock() {
        // Dock 顶边 = h - DOCK_H；页脚线必须严格在上面，否则会被浮层压住。
        let dock_top = 600 - super::super::desktop_shell::DOCK_H;
        let base = page_footer_base(600);
        assert!(base < dock_top, "页脚线 {base} 必须在 Dock 顶边 {dock_top} 之上");
        assert!(dock_top - base <= 56, "页脚不应离 Dock 太远");
    }

    #[test]
    fn files_page_lists_generated_apps() {
        // AI 生成物是 Hib-OS 里"文件"的主要来源，FILES 页必须能看到这一节。
        let lines = page_lines(PageKind::Files);
        assert!(lines.iter().any(|l| l.starts_with("AI APPS")), "缺少 AI APPS 小节");
        assert!(lines.iter().any(|l| l.starts_with("VFS")), "缺少 VFS 小节");
    }

    #[test]
    fn page_draws_card_and_header() {
        let mut mgr = WorkspaceManager::new();
        mgr.open(PageKind::Calendar, 960, 600);
        let mut s = Surface::new(960, 600);
        mgr.draw(&mut s);
        // 页面底色。
        assert_eq!(s.get(4, 300), Some(PAGE_BG));
        // 内容卡片底色（卡片内部左侧留白处）。
        assert_eq!(s.get(PAD_X + 4, 96), Some(CARD_BG));
    }

    #[test]
    fn draw_marks_page_background() {
        let mut mgr = WorkspaceManager::new();
        mgr.open(PageKind::Help, 400, 300);
        let mut s = Surface::new(400, 300);
        mgr.draw(&mut s);
        assert_eq!(s.get(5, 5), Some(PAGE_BG));
    }
}
