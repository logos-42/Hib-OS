//! 全屏工作区 —— 每打开一个新工作区，从桌面展开一扇占据全屏的页面。
//!
//! 工作区是「语义页面」而不是桌面里的小窗口：它覆盖整个画布，顶栏仍保留；
//! 通过 Esc / 顶部下滑 / 左上图标返回桌面；左右滑动或 ⌘Tab 在页面间切换。
//!
//! 页面内容来自真实内核数据（Agent 状态 / 权限 / 文件系统 / 系统监控），
//! 且全部用 ASCII 短标签渲染 —— 位图字体只覆盖 ASCII，中文标签会显示成方块。

use std::sync::{Mutex, OnceLock};

use super::intent::{Intent, PageKind};
use super::surface::Surface;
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
    pub fn draw(&self, frame: &mut Surface) {
        let Some(page) = self.current() else {
            return;
        };
        // 页面底色：近黑，避免抢走内容。
        frame.fill_rect(0, 0, frame.width(), frame.height(), 0xFF161922);

        // 顶部：页面标题 + 强调色细线。
        let title = page.kind.label_en();
        text_render::draw_text(
            frame,
            40,
            30,
            title,
            20.0,
            text_render::FG,
            frame.width() as i32 - 40,
        );
        frame.fill_rect(40, 58, 140, 2, text_render::ACCENT);

        // 内容区：真实数据行，逐行绘制（行距 16px，适配 5x7 字形）。
        let lines = page_lines(page.kind);
        let mut y = 76;
        for line in lines {
            text_render::draw_text(
                frame,
                40,
                y,
                &line,
                12.0,
                0xFFB9BCC4,
                frame.width() as i32 - 40,
            );
            y += 19;
        }
    }
}

/// 按页面类型收集真实内核数据，返回可直接渲染的 ASCII 行。
fn page_lines(kind: PageKind) -> Vec<String> {
    match kind {
        PageKind::Conversation => vec![
            "Say what you want to do.".to_string(),
            "Try: \"open tasks\" / \"show permissions\" / \"back to desktop\".".to_string(),
            String::new(),
            "This page never shows terminal commands.".to_string(),
        ],
        PageKind::Tasks => {
            use crate::ai_os::agent_proc::{agents, AgentPcbState};
            let t = agents().lock().unwrap_or_else(|e| e.into_inner());
            let total = t.iter().count();
            let ready = t.state_count(AgentPcbState::Ready);
            let running = t.state_count(AgentPcbState::Running);
            let blocked = t.state_count(AgentPcbState::Blocked);
            vec![
                format!("agents total  {}", total),
                format!("ready         {}", ready),
                format!("running       {}", running),
                format!("waiting       {}", blocked),
            ]
        }
        PageKind::Permission => {
            let pm = crate::permission::permission_manager()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let agents = pm.list_agents();
            let pending = super::notification::unread_notifications();
            vec![
                format!("agents with permissions  {}", agents.len()),
                format!("notifications waiting   {}", pending),
                String::new(),
                "High-risk actions always ask for your approval.".to_string(),
            ]
        }
        PageKind::Files => {
            let stats = crate::fs::vfs::vfs_stats();
            let mut lines: Vec<String> = stats
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.trim_end().to_string())
                .take(8)
                .collect();
            if lines.is_empty() {
                lines.push("(no files yet)".to_string());
            }
            lines
        }
        PageKind::Observation => {
            let s = crate::monitor::get_stats();
            let up_s = s.system_uptime_ns / 1_000_000_000;
            vec![
                format!("uptime        {}s", up_s),
                format!("tokens live   {}", s.active_tokens),
                format!("tasks done    {}", s.total_tasks_completed),
                format!("tasks failed  {}", s.total_tasks_failed),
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
        PageKind::Calendar => calendar_lines(),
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

/// 日历页面：真实系统日期 + 当月网格（`*` 标记今天）。
fn calendar_lines() -> Vec<String> {
    let (y, m, d, _) = today();
    let first = (d - 1) as i64;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|v| v.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let first_weekday = ((days - first + 4).rem_euclid(7)) as u32;

    let mut lines = vec![
        format!("{} {}", MONTHS[(m - 1) as usize], y),
        format!("TODAY  {:04}-{:02}-{:02}", y, m, d),
        String::new(),
        " SU MO TU WE TH FR SA".to_string(),
    ];

    let mut row = " ".repeat(3 * first_weekday as usize);
    let mut col = first_weekday;
    for day in 1..=days_in_month(y, m) {
        if day == d {
            row.push_str(&format!("{:>2}*", day));
        } else {
            row.push_str(&format!("{:>2} ", day));
        }
        col += 1;
        if col == 7 {
            lines.push(row.clone());
            row.clear();
            col = 0;
        }
    }
    if !row.trim().is_empty() {
        lines.push(row);
    }
    lines.push(String::new());
    lines.push("* = today".to_string());
    lines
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
    fn calendar_marks_today_and_month() {
        let lines = calendar_lines();
        assert!(lines.iter().any(|l| l.starts_with("TODAY")));
        assert!(lines.iter().any(|l| l.contains('*')), "今天应有 * 标记");
        assert!(lines.len() > 6, "应包含当月网格");
    }

    #[test]
    fn draw_marks_page_background() {
        let mut mgr = WorkspaceManager::new();
        mgr.open(PageKind::Help, 400, 300);
        let mut s = Surface::new(400, 300);
        mgr.draw(&mut s);
        assert_eq!(s.get(5, 5), Some(0xFF161922));
    }
}
