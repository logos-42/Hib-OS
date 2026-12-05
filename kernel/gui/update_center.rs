//! 更新中心（Update Center）—— 分批、细粒度、可审计、可回滚的系统更新面。
//!
//! 为什么不是一个「一键升级」大按钮：
//! * 一次性升级无法定位问题，回滚也只能整体回滚；
//! * 用户看不见「改了什么」，AI 也无法在中间步骤介入；
//! * 真实系统升级必须能暂停、逐批验证、失败只回退一批。
//!
//! 因此把一次升级拆成若干**批次（batch）**，每批 ≤3 个文件、变更量小，
//! 并给每批一个显式状态机：
//!
//! ```text
//!   PROPOSED ──review──► REVIEWED ──stage──► STAGED ──apply──► APPLIED
//!                                                        │        │
//!                                                        │      verify
//!                                                        │        ▼
//!                                                        └──► VERIFIED
//!   APPLIED / VERIFIED / STAGED ──rollback──► ROLLED_BACK ──stage──► STAGED
//! ```
//!
//! 三个入口共享同一份状态（不是三套实现）：
//! 1. 窗口按钮：点行选中，点按钮推进；
//! 2. 键盘：↑↓ 选择、Enter 推进、A 自动、R 回滚、P 规划；
//! 3. 指令：`update review 03` / `update apply-all` / `update auto on` /
//!    `update ai 先验证网络层`（见 [`command`]）。
//!
//! 诚实边界：本模块是**规划器 + 审计日志 + 状态机**。每次状态迁移都会
//! 记录它对应的通道动作（`act system/update ...`），但真正的代码替换仍
//! 由 shell / 通道执行；界面不假装「已经升级完成」。

use std::cell::RefCell;

use super::compositor::Compositor;
use super::input::{Effect, Event, Key, MouseButton};
use super::surface::{argb, palette as pal, Rect, Surface};
use super::text_render;
use super::window::{Hit, Window, WindowId};

/// 窗口初始尺寸（外框，含标题栏）。
pub const WIN_W: u32 = 640;
pub const WIN_H: u32 = 470;
/// 窗口标题。
pub const TITLE: &str = "UPDATE CENTER";

const PAD: i32 = 14;
const ROW_H: i32 = 22;
/// 状态胶囊宽度：容纳最长标签 `PROPOSED`（9px 字号）并留出左右内边距。
const CHIP_W: u32 = 78;
const BTN_H: i32 = 22;
const TABLE_TOP: i32 = 64;
const BTN_ROW1_Y: i32 = 270;
const BTN_ROW2_Y: i32 = 298;
const LOG_TOP: i32 = 332;
const LOG_LINES: usize = 5;

// ============================================================================
// 数据模型
// ============================================================================

/// 风险等级：决定是否需要单独验证窗口。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    Low,
    Medium,
    High,
}

impl Risk {
    fn label(self) -> &'static str {
        match self {
            Risk::Low => "LOW",
            Risk::Medium => "MED",
            Risk::High => "HIGH",
        }
    }

    fn color(self) -> u32 {
        match self {
            Risk::Low => pal::GREEN,
            Risk::Medium => pal::YELLOW,
            Risk::High => pal::RED,
        }
    }
}

/// 批次状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Proposed,
    Reviewed,
    Staged,
    Applied,
    Verified,
    RolledBack,
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Stage::Proposed => "PROPOSED",
            Stage::Reviewed => "REVIEWED",
            Stage::Staged => "STAGED",
            Stage::Applied => "APPLIED",
            Stage::Verified => "VERIFIED",
            Stage::RolledBack => "ROLLED BACK",
        }
    }

    fn short(self) -> &'static str {
        match self {
            Stage::Proposed => "PROP",
            Stage::Reviewed => "REVIEW",
            Stage::Staged => "STAGE",
            Stage::Applied => "APPLY",
            Stage::Verified => "VERIFY",
            Stage::RolledBack => "ROLLBK",
        }
    }

    fn color(self) -> u32 {
        match self {
            Stage::Proposed => pal::OVERLAY0,
            Stage::Reviewed => pal::BLUE,
            Stage::Staged => pal::MAUVE,
            Stage::Applied => pal::YELLOW,
            Stage::Verified => pal::GREEN,
            Stage::RolledBack => pal::RED,
        }
    }

    /// 正常推进的下一状态（已终结返回 None）。
    fn forward(self) -> Option<Stage> {
        match self {
            Stage::Proposed => Some(Stage::Reviewed),
            Stage::Reviewed => Some(Stage::Staged),
            Stage::Staged => Some(Stage::Applied),
            Stage::Applied => Some(Stage::Verified),
            Stage::Verified => None,
            Stage::RolledBack => Some(Stage::Staged),
        }
    }
}

/// 一个更新批次。`files` / `delta` 是**计划**规模（估算），不是已执行结果。
#[derive(Clone, Debug)]
pub struct Batch {
    pub id: &'static str,
    pub title: &'static str,
    pub area: &'static str,
    pub files: &'static [&'static str],
    pub delta: u32,
    pub risk: Risk,
    pub stage: Stage,
}

struct Spec {
    id: &'static str,
    title: &'static str,
    area: &'static str,
    files: &'static [&'static str],
    delta: u32,
    risk: Risk,
}

/// 计划中的 9 个批次：细到单文件/双文件，便于逐批验证与回滚。
const SPECS: [Spec; 9] = [
    Spec {
        id: "01",
        title: "host fiber fallback",
        area: "kernel",
        files: &["kernel/fiber.rs"],
        delta: 120,
        risk: Risk::Medium,
    },
    Spec {
        id: "02",
        title: "command palette",
        area: "gui",
        files: &["kernel/gui/palette.rs"],
        delta: 180,
        risk: Risk::Low,
    },
    Spec {
        id: "03",
        title: "update center",
        area: "gui",
        files: &["kernel/gui/update_center.rs"],
        delta: 320,
        risk: Risk::Low,
    },
    Spec {
        id: "04",
        title: "top bar status",
        area: "shell",
        files: &["kernel/gui/desktop_shell/topbar.rs"],
        delta: 90,
        risk: Risk::Low,
    },
    Spec {
        id: "05",
        title: "dock interactions",
        area: "shell",
        files: &["kernel/gui/desktop_shell/dock.rs"],
        delta: 110,
        risk: Risk::Medium,
    },
    Spec {
        id: "06",
        title: "ai overlay routing",
        area: "gui",
        files: &["kernel/gui/ai_overlay.rs", "kernel/gui/intent.rs"],
        delta: 160,
        risk: Risk::Medium,
    },
    Spec {
        id: "07",
        title: "network stack",
        area: "net",
        files: &["kernel/net/mod.rs", "kernel/net/tcp.rs"],
        delta: 120,
        risk: Risk::High,
    },
    Spec {
        id: "08",
        title: "vfs write path",
        area: "fs",
        files: &["kernel/fs/vfs.rs"],
        delta: 100,
        risk: Risk::High,
    },
    Spec {
        id: "09",
        title: "design spec doc",
        area: "docs",
        files: &["docs/20-GUI-设计规范.md"],
        delta: 240,
        risk: Risk::Low,
    },
];

/// 更新中心状态。
pub struct UpdateCenter {
    pub open: bool,
    pub window: Option<WindowId>,
    pub selected: usize,
    pub auto: bool,
    /// 是否已经生成计划（未生成前不允许推进）。
    pub built: bool,
    pub batches: Vec<Batch>,
    pub log: Vec<String>,
    pub ai_note: String,
    pub last: String,
    pub opened: u64,
}

impl UpdateCenter {
    fn new() -> Self {
        let batches = SPECS
            .iter()
            .map(|s| Batch {
                id: s.id,
                title: s.title,
                area: s.area,
                files: s.files,
                delta: s.delta,
                risk: s.risk,
                stage: Stage::Proposed,
            })
            .collect();
        Self {
            open: false,
            window: None,
            selected: 0,
            auto: false,
            built: false,
            batches,
            log: vec!["update center ready — press PLAN to build batches".into()],
            ai_note: String::new(),
            last: "ready".into(),
            opened: 0,
        }
    }

    fn note(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        self.last = msg.clone();
        let n = self.log.len() + 1;
        self.log.push(format!("{} {}", n, msg));
        while self.log.len() > 64 {
            self.log.remove(0);
        }
    }

    fn counts(&self) -> (usize, usize, usize, usize) {
        let verified = self.batches.iter().filter(|b| b.stage == Stage::Verified).count();
        let applied = self.batches.iter().filter(|b| b.stage == Stage::Applied).count();
        let rolled = self.batches.iter().filter(|b| b.stage == Stage::RolledBack).count();
        (self.batches.len(), verified, applied, rolled)
    }

    /// 生成/重置计划：所有批次回到 PROPOSED。
    pub fn plan(&mut self) -> String {
        for b in &mut self.batches {
            b.stage = Stage::Proposed;
        }
        self.built = true;
        self.selected = 0;
        let files: u32 = self.batches.iter().map(|b| b.files.len() as u32).sum();
        let delta: u32 = self.batches.iter().map(|b| b.delta).sum();
        let msg = format!(
            "plan built: {} batches / {} files / ~{} changed lines",
            self.batches.len(),
            files,
            delta
        );
        self.note(msg.clone());
        msg
    }

    /// 按 id（前缀或标题子串）找到批次下标。
    pub fn find(&self, key: &str) -> Option<usize> {
        let key = key.trim().to_ascii_lowercase();
        if key.is_empty() {
            return None;
        }
        self.batches
            .iter()
            .position(|b| b.id == key)
            .or_else(|| self.batches.iter().position(|b| b.id.starts_with(&key)))
            .or_else(|| {
                self.batches
                    .iter()
                    .position(|b| b.title.to_ascii_lowercase().contains(&key))
            })
    }

    /// 显式迁移到目标状态（拒绝跳跃，例如 PROPOSED 直接 APPLIED）。
    pub fn transition(&mut self, index: usize, target: Stage) -> Result<String, String> {
        if !self.built {
            let msg = "plan not built — press PLAN first".to_string();
            self.note(msg.clone());
            return Err(msg);
        }
        let Some(b) = self.batches.get_mut(index) else {
            return Err(format!("batch #{} not found", index + 1));
        };
        let from = b.stage;
        let ok = match target {
            Stage::Reviewed => matches!(from, Stage::Proposed | Stage::RolledBack),
            Stage::Staged => matches!(from, Stage::Reviewed | Stage::RolledBack),
            Stage::Applied => from == Stage::Staged,
            Stage::Verified => from == Stage::Applied,
            Stage::RolledBack => matches!(from, Stage::Staged | Stage::Applied | Stage::Verified),
            Stage::Proposed => false,
        };
        if !ok {
            let msg = format!(
                "{}: cannot {} from {}",
                b.id,
                target.short(),
                from.label()
            );
            self.note(msg.clone());
            return Err(msg);
        }
        b.stage = target;
        let (id, title) = (b.id, b.title);
        let msg = format!(
            "{} {} · {} -> {}  (act system/update {} {})",
            id,
            title,
            from.label(),
            target.label(),
            target.short().to_ascii_lowercase(),
            id
        );
        self.note(msg.clone());
        if target == Stage::Verified && self.auto {
            self.auto_stage_next();
        }
        Ok(msg)
    }

    /// 推进选中批次一格。
    pub fn advance(&mut self, index: usize) -> Result<String, String> {
        let Some(b) = self.batches.get(index) else {
            return Err(format!("batch #{} not found", index + 1));
        };
        match b.stage.forward() {
            Some(next) => self.transition(index, next),
            None => {
                let msg = format!("{} already verified", b.id);
                self.note(msg.clone());
                Err(msg)
            }
        }
    }

    /// 自动模式：某一批 verified 后，把下一批低风险批次预置为 STAGED。
    fn auto_stage_next(&mut self) {
        let next = self
            .batches
            .iter()
            .position(|b| matches!(b.stage, Stage::Proposed | Stage::Reviewed));
        let Some(i) = next else { return };
        if self.batches[i].stage == Stage::Proposed {
            self.batches[i].stage = Stage::Reviewed;
        }
        self.batches[i].stage = Stage::Staged;
        let msg = format!(
            "AUTO: staged next batch {} {} (risk {})",
            self.batches[i].id,
            self.batches[i].title,
            self.batches[i].risk.label()
        );
        self.note(msg);
    }

    /// 推进第一个未 verified 的批次。
    pub fn next(&mut self) -> Result<String, String> {
        if !self.built {
            self.plan();
        }
        let Some(i) = self.batches.iter().position(|b| b.stage != Stage::Verified) else {
            let msg = "all batches verified".to_string();
            self.note(msg.clone());
            return Err(msg);
        };
        self.selected = i;
        self.advance(i)
    }

    /// 把计划内所有批次推进到 APPLIED（不自动 verify，留给用户逐批验证）。
    pub fn apply_all(&mut self) -> String {
        if !self.built {
            self.plan();
        }
        let mut moved = 0usize;
        for b in &mut self.batches {
            while b.stage != Stage::Applied && b.stage != Stage::Verified {
                match b.stage {
                    Stage::Proposed => b.stage = Stage::Reviewed,
                    Stage::Reviewed | Stage::RolledBack => b.stage = Stage::Staged,
                    Stage::Staged => b.stage = Stage::Applied,
                    _ => break,
                }
                moved += 1;
            }
        }
        let msg = format!(
            "apply-all: {} state transitions, {} batches at APPLIED/VERIFIED",
            moved,
            self.batches
                .iter()
                .filter(|b| matches!(b.stage, Stage::Applied | Stage::Verified))
                .count()
        );
        self.note(msg.clone());
        msg
    }

    pub fn rollback(&mut self, index: usize) -> Result<String, String> {
        self.transition(index, Stage::RolledBack)
    }

    pub fn set_auto(&mut self, on: bool) -> String {
        self.auto = on;
        let msg = format!("auto mode {}", if on { "ON — verified batch stages the next one" } else { "OFF" });
        self.note(msg.clone());
        msg
    }

    /// 本地启发式审查（不调用外部模型，不假装是模型输出）。
    pub fn ai_review(&mut self, prompt: &str) -> String {
        if !self.built {
            self.plan();
        }
        let total_files: usize = self.batches.iter().map(|b| b.files.len()).sum();
        let total_delta: u32 = self.batches.iter().map(|b| b.delta).sum();
        let high: Vec<&str> = self
            .batches
            .iter()
            .filter(|b| b.risk == Risk::High)
            .map(|b| b.id)
            .collect();
        let intent = if prompt.trim().is_empty() { "整体升级" } else { prompt.trim() };
        let mut out = String::new();
        out.push_str("AI REVIEW（本地启发式，未调用外部模型）\n");
        out.push_str(&format!("意图: {}\n", intent));
        out.push_str(&format!(
            "规模: {} 批 / {} 文件 / 约 {} 行\n",
            self.batches.len(),
            total_files,
            total_delta
        ));
        out.push_str(&format!(
            "高风险批次: {}\n",
            if high.is_empty() { "无".to_string() } else { high.join(", ") }
        ));
        out.push_str("建议顺序: 01-05 可连续推进；06/07/08 逐批 verify；09 最后合入\n");

        // 自动模式下的「程序性升级反应」：低风险批次直接预置为 STAGED。
        if self.auto {
            let mut staged = 0;
            for b in &mut self.batches {
                if b.risk == Risk::Low && b.stage == Stage::Proposed {
                    b.stage = Stage::Staged;
                    staged += 1;
                }
            }
            if staged > 0 {
                out.push_str(&format!("AUTO: 已预置 {} 个低风险批次为 STAGED\n", staged));
            }
        }
        self.ai_note = out.clone();
        self.note(format!("ai review: {} 批，高风险 {}", self.batches.len(), high.len()));
        out
    }

    /// 供 shell 打印的一行摘要。
    pub fn status(&self) -> String {
        let (total, verified, applied, rolled) = self.counts();
        format!(
            "update center open={} win={:?} plan={} batches={} verified={} applied={} rolled_back={} auto={} selected={} last={}",
            self.open,
            self.window,
            if self.built { "built" } else { "none" },
            total,
            verified,
            applied,
            rolled,
            if self.auto { "on" } else { "off" },
            self.selected,
            self.last
        )
    }

    /// 表格形式列出所有批次。
    pub fn list(&self) -> String {
        let mut out = String::new();
        out.push_str("ID  STAGE        FILES  +LOC  RISK  AREA    TITLE\n");
        for b in &self.batches {
            out.push_str(&format!(
                "{:<3} {:<12} {:<6} {:<5} {:<5} {:<7} {}\n",
                b.id,
                b.stage.label(),
                b.files.len(),
                b.delta,
                b.risk.label(),
                b.area,
                b.title
            ));
        }
        out.push_str(&format!(
            "{} batches / {} files / ~{} lines\n",
            self.batches.len(),
            self.batches.iter().map(|b| b.files.len()).sum::<usize>(),
            self.batches.iter().map(|b| b.delta).sum::<u32>()
        ));
        out
    }
}

thread_local! {
    /// 更新中心是单线程桌面会话的状态；thread-local 让并行测试彼此隔离。
    static UPDATE: RefCell<UpdateCenter> = RefCell::new(UpdateCenter::new());
}

/// 只读访问。
pub fn with<R>(f: impl FnOnce(&UpdateCenter) -> R) -> R {
    UPDATE.with(|u| f(&u.borrow()))
}

/// 可变访问。
pub fn with_mut<R>(f: impl FnOnce(&mut UpdateCenter) -> R) -> R {
    UPDATE.with(|u| f(&mut u.borrow_mut()))
}

/// 重置为初始状态（测试 / `update reset`）。
pub fn reset() {
    UPDATE.with(|u| *u.borrow_mut() = UpdateCenter::new());
}

/// 是否已有打开的更新中心窗口。
pub fn is_open() -> bool {
    with(|u| u.open && u.window.is_some())
}

/// 供 shell / 状态栏使用的一行摘要。
pub fn status() -> String {
    with(|u| u.status())
}

// ============================================================================
// 窗口
// ============================================================================

/// 打开更新中心（已打开则聚焦并返回同一窗口）。
pub fn open(comp: &mut Compositor) -> WindowId {
    let existing = with(|u| u.window.filter(|id| comp.window(*id).is_some()));
    if let Some(id) = existing {
        comp.focus(id);
        with_mut(|u| u.open = true);
        return id;
    }
    let id = comp.open(TITLE, WIN_W, WIN_H, pal::TEAL);
    with_mut(|u| {
        u.window = Some(id);
        u.open = true;
        u.opened += 1;
        u.note(format!("window opened win#{}", id));
    });
    comp.focus(id);
    id
}

/// 关闭窗口（状态保留，计划不丢）。
pub fn close(comp: &mut Compositor) {
    let id = with(|u| u.window);
    if let Some(id) = id {
        comp.close(id);
    }
    with_mut(|u| {
        u.window = None;
        u.open = false;
    });
}

/// 每帧把客户端内容画到更新中心窗口上（由合成器调用）。
pub fn paint(windows: &mut [Window]) {
    let id = with(|u| u.window);
    let Some(id) = id else { return };
    let Some(w) = windows.iter_mut().find(|w| w.id == id) else {
        with_mut(|u| {
            u.window = None;
            u.open = false;
        });
        return;
    };
    with(|u| render_client(&mut w.client, u));
}

// ============================================================================
// 布局与绘制
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Btn {
    Plan,
    Review,
    Stage,
    Apply,
    Verify,
    Rollback,
    ApplyAll,
    Auto,
    Ai,
    Close,
}

impl Btn {
    fn label(self, auto: bool) -> &'static str {
        match self {
            Btn::Plan => "PLAN",
            Btn::Review => "REVIEW",
            Btn::Stage => "STAGE",
            Btn::Apply => "APPLY",
            Btn::Verify => "VERIFY",
            Btn::Rollback => "ROLLBACK",
            Btn::ApplyAll => "APPLY ALL",
            Btn::Auto => {
                if auto {
                    "AUTO ON"
                } else {
                    "AUTO OFF"
                }
            }
            Btn::Ai => "AI REVIEW",
            Btn::Close => "CLOSE",
        }
    }
}

fn row_rect(i: usize, w: i32) -> Rect {
    Rect::new(
        PAD,
        TABLE_TOP + i as i32 * ROW_H,
        (w - PAD * 2).max(40) as u32,
        (ROW_H - 2) as u32,
    )
}

fn button_rects(w: i32) -> Vec<(Btn, Rect)> {
    let row1 = [Btn::Plan, Btn::Review, Btn::Stage, Btn::Apply, Btn::Verify];
    let row2 = [Btn::Rollback, Btn::ApplyAll, Btn::Auto, Btn::Ai, Btn::Close];
    let mut out = Vec::new();
    // 两行同宽同列，形成对齐的按钮网格（每行 5 个 × 88px）。
    for (row, y, bw) in [(row1, BTN_ROW1_Y, 88), (row2, BTN_ROW2_Y, 88)] {
        let total = row.len() as i32 * bw + (row.len() as i32 - 1) * 6;
        let mut x = PAD.max((w - total) / 2);
        for b in row {
            out.push((b, Rect::new(x, y, bw as u32, BTN_H as u32)));
            x += bw + 6;
        }
    }
    out
}

fn hit_row(cx: i32, cy: i32, w: i32, count: usize) -> Option<usize> {
    (0..count).find(|i| row_rect(*i, w).contains(cx, cy))
}

fn hit_button(cx: i32, cy: i32, w: i32) -> Option<Btn> {
    button_rects(w)
        .into_iter()
        .find(|(_, r)| r.contains(cx, cy))
        .map(|(b, _)| b)
}

fn txt(s: &mut Surface, x: i32, y: i32, text: &str, px: f32, color: u32, max_x: i32) {
    text_render::draw_text(s, x, y, text, px, color, max_x);
}

fn text_w(text: &str, px: f32) -> i32 {
    text_render::measure(text, px)
}

fn right_text(s: &mut Surface, right: i32, y: i32, text: &str, px: f32, color: u32) {
    let x = right - text_w(text, px);
    txt(s, x, y, text, px, color, right + 2);
}

fn button_enabled(uc: &UpdateCenter, b: Btn) -> bool {
    match b {
        Btn::Plan | Btn::Auto | Btn::Ai | Btn::Close => true,
        Btn::ApplyAll => uc.built,
        _ => {
            if !uc.built {
                return false;
            }
            let Some(batch) = uc.batches.get(uc.selected) else {
                return false;
            };
            match b {
                Btn::Review => matches!(batch.stage, Stage::Proposed | Stage::RolledBack),
                Btn::Stage => matches!(batch.stage, Stage::Reviewed | Stage::RolledBack),
                Btn::Apply => batch.stage == Stage::Staged,
                Btn::Verify => batch.stage == Stage::Applied,
                Btn::Rollback => matches!(
                    batch.stage,
                    Stage::Staged | Stage::Applied | Stage::Verified
                ),
                _ => false,
            }
        }
    }
}

fn render_client(s: &mut Surface, uc: &UpdateCenter) {
    let w = s.width() as i32;
    let h = s.height() as i32;
    s.fill(pal::BASE);
    s.fill_rect(0, 0, s.width(), 2, pal::TEAL);

    // 1) 标题行。
    txt(s, PAD, 8, "BATCH PLAN", 13.0, pal::TEAL, w - PAD);
    let auto = if uc.auto { "AUTO ON" } else { "AUTO OFF" };
    right_text(
        s,
        w - PAD,
        10,
        auto,
        10.0,
        if uc.auto { pal::GREEN } else { pal::OVERLAY0 },
    );

    // 2) 摘要。
    let (total, verified, applied, rolled) = uc.counts();
    let summary = format!(
        "{} batches · {} verified · {} applied · {} rollback · plan {}",
        total,
        verified,
        applied,
        rolled,
        if uc.built { "built" } else { "not built" }
    );
    txt(s, PAD, 27, &summary, 10.0, pal::SUBTEXT0, w - PAD);

    // 3) 进度条：每批一段，颜色=状态。
    let bar = Rect::new(PAD, 44, (w - PAD * 2).max(10) as u32, 6);
    s.fill_round_rect(bar, 3, pal::SURFACE0);
    let n = uc.batches.len().max(1) as i32;
    let gap = 3;
    let seg = ((bar.w as i32 - gap * (n - 1)) / n).max(2);
    for (i, b) in uc.batches.iter().enumerate() {
        let r = Rect::new(
            bar.x + i as i32 * (seg + gap),
            bar.y,
            seg as u32,
            bar.h,
        );
        s.fill_round_rect(r, 2, b.stage.color());
    }

    // 4) 列头。
    txt(s, PAD + 4, 53, "ID", 9.0, pal::OVERLAY0, w);
    txt(s, PAD + 30, 53, "BATCH", 9.0, pal::OVERLAY0, w);
    // 胶囊列宽度按最长状态标签（PROPOSED）留足内边距，避免文字贴边。
    let stage_x = w - PAD - 82;
    right_text(s, stage_x - 4, 53, "FILES", 9.0, pal::OVERLAY0);
    right_text(s, stage_x - 46, 53, "+LOC", 9.0, pal::OVERLAY0);
    right_text(s, stage_x - 96, 53, "RISK", 9.0, pal::OVERLAY0);
    txt(s, stage_x + 2, 53, "STAGE", 9.0, pal::OVERLAY0, w);

    // 5) 批次行。
    for (i, b) in uc.batches.iter().enumerate() {
        let r = row_rect(i, w);
        let sel = i == uc.selected;
        if sel {
            s.fill_round_rect(r, 4, pal::SURFACE0);
            s.fill_rect(r.x, r.y + 3, 2, r.h.saturating_sub(6), pal::TEAL);
        }
        // 10px 字号的墨迹高 9px、行高 20px：y = 行顶 + 3 时上下各留 5~6px，视觉居中。
        let y = r.y + 3;
        txt(
            s,
            r.x + 6,
            y,
            b.id,
            10.0,
            if sel { pal::TEAL } else { pal::OVERLAY1 },
            r.right(),
        );
        txt(
            s,
            r.x + 30,
            y,
            b.title,
            10.5,
            if sel { pal::TEXT } else { pal::SUBTEXT0 },
            stage_x - 100,
        );
        right_text(s, stage_x - 4, y, &format!("{}", b.files.len()), 10.0, pal::SUBTEXT0);
        right_text(s, stage_x - 46, y, &format!("{}", b.delta), 10.0, pal::SUBTEXT0);
        right_text(s, stage_x - 96, y, b.risk.label(), 9.5, b.risk.color());
        // 状态胶囊。
        let chip = Rect::new(stage_x, r.y + 3, CHIP_W, 16);
        s.fill_round_rect(chip, 7, argb(70, 0, 0, 0));
        s.draw_rect(chip.x, chip.y, chip.w, chip.h, b.stage.color(), 1);
        let label = b.stage.label();
        let lx = chip.x + (chip.w as i32 - text_w(label, 9.0)) / 2;
        txt(s, lx.max(chip.x + 3), chip.y + 1, label, 9.0, b.stage.color(), chip.right());
    }

    // 6) 按钮。
    for (btn, r) in button_rects(w) {
        let enabled = button_enabled(uc, btn);
        let active = btn == Btn::Auto && uc.auto;
        let fill = if !enabled {
            pal::CRUST
        } else if active {
            argb(90, 0xa6, 0xe3, 0xa1)
        } else {
            pal::SURFACE0
        };
        s.fill_round_rect(r, 5, fill);
        s.draw_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            if enabled { pal::SURFACE1 } else { pal::SURFACE0 },
            1,
        );
        let label = btn.label(uc.auto);
        let color = if !enabled {
            pal::OVERLAY0
        } else if active {
            pal::GREEN
        } else if btn == Btn::Apply {
            pal::TEAL
        } else {
            pal::TEXT
        };
        let lx = r.x + (r.w as i32 - text_w(label, 9.5)) / 2;
        txt(s, lx.max(r.x + 3), r.y + 6, label, 9.5, color, r.right());
    }

    // 7) 审计日志：做成填满底部的面板，末尾固定一行 LAST 状态，
    //    避免窗口下方出现大片空白。
    let panel = Rect::new(
        PAD - 6,
        LOG_TOP - 8,
        (w - (PAD - 6) * 2).max(40) as u32,
        (h - (LOG_TOP - 8) - 8).max(24) as u32,
    );
    s.fill_round_rect(panel, 8, pal::MANTLE);
    s.draw_rect(panel.x, panel.y, panel.w, panel.h, pal::SURFACE0, 1);

    txt(s, PAD, LOG_TOP, "AUDIT LOG", 9.0, pal::OVERLAY0, w - PAD);
    let shown = uc.log.len().min(LOG_LINES);
    let start = uc.log.len() - shown;
    for (i, line) in uc.log[start..].iter().enumerate() {
        let y = LOG_TOP + 14 + i as i32 * 16;
        if y + 12 > panel.bottom() - 18 {
            break;
        }
        txt(s, PAD, y, "›", 10.0, pal::TEAL, w);
        txt(s, PAD + 12, y, line, 9.5, pal::SUBTEXT0, panel.right() - 6);
    }
    // 底部状态：最近一次动作，与上面的历史日志互为"当前态 / 变更流"。
    let sep_y = panel.bottom() - 20;
    s.fill_rect(panel.x + 8, sep_y, panel.w.saturating_sub(16), 1, pal::SURFACE0);
    txt(s, PAD, sep_y + 5, "LAST", 9.0, pal::OVERLAY0, w - PAD);
    txt(s, PAD + 34, sep_y + 5, &uc.last, 9.5, pal::TEAL, panel.right() - 6);
}

// ============================================================================
// 输入
// ============================================================================

/// 更新中心消费事件（只在点击自己客户端 / 自己持有焦点时返回 Some）。
pub fn intercept(comp: &mut Compositor, ev: &Event) -> Option<Vec<Effect>> {
    let id = with(|u| u.window)?;
    let focused = comp.focused() == Some(id);

    match ev {
        Event::MouseDown { x, y, button } => {
            if *button != MouseButton::Left {
                return None;
            }
            let hit = comp.hit_test(*x, *y);
            let Some((hid, Hit::Client)) = hit else { return None };
            if hid != id {
                return None;
            }
            let client = comp.window(id)?.client_rect();
            let (cx, cy) = (x - client.x, y - client.y);
            let mut close_after = false;
            with_mut(|u| {
                if let Some(btn) = hit_button(cx, cy, client.w as i32) {
                    if btn == Btn::Close {
                        close_after = true;
                    } else {
                        apply_button(u, btn);
                    }
                } else if let Some(row) = hit_row(cx, cy, client.w as i32, u.batches.len()) {
                    u.selected = row;
                }
            });
            if close_after {
                close(comp);
                return Some(vec![Effect::Closed(id), Effect::Focused(comp.focused()), Effect::Redraw]);
            }
            Some(vec![Effect::Redraw])
        }
        Event::KeyDown(key) if focused => {
            // 全局快捷键仍优先（⌘K 打开命令板、⌘Tab 切页），不被窗口吃掉。
            if let Key::Other(s) = key {
                if matches!(
                    s.as_str(),
                    "cmd+k" | "cmd+space" | "ctrl+k" | "cmdtab" | "cmdshift tab"
                ) {
                    return None;
                }
            }
            let mut close_after = false;
            with_mut(|u| match key {
                Key::Up => u.selected = u.selected.saturating_sub(1),
                Key::Down => {
                    if !u.batches.is_empty() {
                        u.selected = (u.selected + 1).min(u.batches.len() - 1);
                    }
                }
                Key::Enter => {
                    let _ = u.advance(u.selected);
                }
                Key::Escape => close_after = true,
                Key::Char('p') | Key::Char('P') => {
                    u.plan();
                }
                Key::Char('a') | Key::Char('A') => {
                    let on = !u.auto;
                    u.set_auto(on);
                }
                Key::Char('r') | Key::Char('R') => {
                    let _ = u.rollback(u.selected);
                }
                Key::Char('v') | Key::Char('V') => {
                    let _ = u.transition(u.selected, Stage::Verified);
                }
                Key::Char('i') | Key::Char('I') => {
                    u.ai_review("");
                }
                _ => {}
            });
            if close_after {
                close(comp);
                return Some(vec![Effect::Closed(id), Effect::Focused(comp.focused()), Effect::Redraw]);
            }
            Some(vec![Effect::Redraw])
        }
        _ => None,
    }
}

fn apply_button(u: &mut UpdateCenter, btn: Btn) {
    match btn {
        Btn::Plan => {
            u.plan();
        }
        Btn::Review => {
            let _ = u.transition(u.selected, Stage::Reviewed);
        }
        Btn::Stage => {
            let _ = u.transition(u.selected, Stage::Staged);
        }
        Btn::Apply => {
            let _ = u.transition(u.selected, Stage::Applied);
        }
        Btn::Verify => {
            let _ = u.transition(u.selected, Stage::Verified);
        }
        Btn::Rollback => {
            let _ = u.rollback(u.selected);
        }
        Btn::ApplyAll => {
            u.apply_all();
        }
        Btn::Auto => {
            let on = !u.auto;
            u.set_auto(on);
        }
        Btn::Ai => {
            u.ai_review("");
        }
        Btn::Close => {}
    }
}

// ============================================================================
// 指令通道
// ============================================================================

/// 执行 `update ...` 指令，返回可打印文本。
///
/// 用法：
/// ```text
/// update status | list | log | plan | reset
/// update next | apply-all
/// update review|stage|apply|verify|rollback <id>
/// update auto [on|off]
/// update ai [意图描述]
/// ```
pub fn command(args: &[&str]) -> String {
    let sub = args.first().copied().unwrap_or("status").to_ascii_lowercase();
    with_mut(|u| match sub.as_str() {
        "status" | "info" => u.status(),
        "list" | "ls" => u.list(),
        "log" => {
            if u.log.is_empty() {
                "(empty)".to_string()
            } else {
                u.log.join("\n")
            }
        }
        "plan" | "build" => u.plan(),
        "reset" => {
            *u = UpdateCenter::new();
            "update center reset".to_string()
        }
        "next" | "advance" => match u.next() {
            Ok(msg) => msg,
            Err(msg) => msg,
        },
        "apply-all" | "all" => u.apply_all(),
        "auto" => {
            let on = match args.get(1).copied() {
                Some("on") | Some("1") | Some("true") => true,
                Some("off") | Some("0") | Some("false") => false,
                _ => !u.auto,
            };
            u.set_auto(on)
        }
        "ai" | "review-all" => {
            let prompt = args.get(1..).map(|r| r.join(" ")).unwrap_or_default();
            u.ai_review(&prompt)
        }
        "review" | "stage" | "apply" | "verify" | "rollback" => {
            let key = args.get(1).copied().unwrap_or("");
            let Some(i) = u.find(key) else {
                return format!("未知批次: {key}（先运行 update list）");
            };
            u.selected = i;
            let target = match sub.as_str() {
                "review" => Stage::Reviewed,
                "stage" => Stage::Staged,
                "apply" => Stage::Applied,
                "verify" => Stage::Verified,
                _ => Stage::RolledBack,
            };
            match u.transition(i, target) {
                Ok(msg) | Err(msg) => msg,
            }
        }
        other => format!(
            "未知子命令: update {other}\n用法: update status|list|log|plan|reset|next|apply-all|auto [on|off]|ai [意图]|review|stage|apply|verify|rollback <id>"
        ),
    })
}

// ============================================================================
// 测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> &'static () {
        reset();
        &()
    }

    #[test]
    fn plan_builds_fine_grained_batches() {
        fresh();
        let msg = with_mut(|u| u.plan());
        assert!(msg.contains("9 batches"), "{}", msg);
        with(|u| {
            assert_eq!(u.batches.len(), 9);
            assert!(u.batches.iter().all(|b| b.files.len() <= 3));
            assert!(u.batches.iter().all(|b| b.stage == Stage::Proposed));
            assert!(u.batches.iter().any(|b| b.risk == Risk::High));
        });
    }

    #[test]
    fn transition_order_is_enforced() {
        fresh();
        with_mut(|u| u.plan());
        let err = with_mut(|u| u.transition(0, Stage::Applied).unwrap_err());
        assert!(err.contains("cannot"), "{}", err);
        with_mut(|u| {
            u.transition(0, Stage::Reviewed).unwrap();
            u.transition(0, Stage::Staged).unwrap();
            u.transition(0, Stage::Applied).unwrap();
            assert_eq!(u.batches[0].stage, Stage::Applied);
        });
    }

    #[test]
    fn auto_mode_stages_next_after_verify() {
        fresh();
        with_mut(|u| {
            u.plan();
            u.set_auto(true);
            u.transition(0, Stage::Reviewed).unwrap();
            u.transition(0, Stage::Staged).unwrap();
            u.transition(0, Stage::Applied).unwrap();
            u.transition(0, Stage::Verified).unwrap();
            assert_eq!(u.batches[1].stage, Stage::Staged);
        });
    }

    #[test]
    fn rollback_requires_applied_or_staged() {
        fresh();
        with_mut(|u| u.plan());
        assert!(with_mut(|u| u.rollback(0)).is_err());
        with_mut(|u| {
            u.transition(0, Stage::Reviewed).unwrap();
            u.transition(0, Stage::Staged).unwrap();
        });
        assert!(with_mut(|u| u.rollback(0)).is_ok());
        with(|u| assert_eq!(u.batches[0].stage, Stage::RolledBack));
    }

    #[test]
    fn next_advances_first_unfinished_batch() {
        fresh();
        with_mut(|u| u.plan());
        with_mut(|u| u.next()).unwrap();
        with(|u| assert_eq!(u.batches[0].stage, Stage::Reviewed));
        with_mut(|u| u.next()).unwrap();
        with(|u| assert_eq!(u.batches[0].stage, Stage::Staged));
    }

    #[test]
    fn apply_all_reaches_applied_without_verify() {
        fresh();
        let msg = with_mut(|u| u.apply_all());
        assert!(msg.contains("apply-all"));
        with(|u| {
            assert!(u.batches.iter().all(|b| b.stage == Stage::Applied));
        });
    }

    #[test]
    fn ai_review_is_labelled_heuristic() {
        fresh();
        let out = with_mut(|u| u.ai_review("先验证网络层"));
        assert!(out.contains("本地启发式"));
        assert!(out.contains("07"));
        assert!(out.contains("先验证网络层"));
    }

    #[test]
    fn command_parses_ids_and_rejects_jumps() {
        fresh();
        command(&["plan"]);
        let out = command(&["apply", "02"]);
        assert!(out.contains("cannot"), "{}", out);
        command(&["review", "02"]);
        command(&["stage", "02"]);
        let out = command(&["apply", "02"]);
        assert!(out.contains("APPLIED"), "{}", out);
    }

    #[test]
    fn open_is_idempotent_and_paints_client() {
        fresh();
        let mut c = Compositor::new(960, 600);
        let a = open(&mut c);
        let b = open(&mut c);
        assert_eq!(a, b);
        assert_eq!(c.windows().len(), 1);
        paint(c.windows_mut());
        let w = c.window(a).unwrap();
        // 顶部强调线与背景色已画上。
        assert_eq!(w.client.get(4, 0), Some(pal::TEAL));
        assert_eq!(w.client.get(4, 8), Some(pal::BASE));
    }

    #[test]
    fn hit_tests_match_layout() {
        fresh();
        with_mut(|u| u.plan());
        let w = 638;
        assert_eq!(hit_row(PAD + 2, TABLE_TOP + 4, w, 9), Some(0));
        assert_eq!(hit_row(PAD + 2, TABLE_TOP + ROW_H + 4, w, 9), Some(1));
        let plan = button_rects(w)
            .into_iter()
            .find(|(b, _)| *b == Btn::Plan)
            .unwrap()
            .1;
        assert_eq!(hit_button(plan.x + 2, plan.y + 2, w), Some(Btn::Plan));
        assert!(hit_button(PAD + 4, LOG_TOP, w).is_none());
    }

    #[test]
    fn click_selects_row_and_applies() {
        fresh();
        let mut c = Compositor::new(960, 600);
        let id = open(&mut c);
        let client = c.window(id).unwrap().client_rect();
        // 1) 点 PLAN。
        let plan_btn = button_rects(client.w as i32)
            .into_iter()
            .find(|(b, _)| *b == Btn::Plan)
            .unwrap()
            .1;
        let ev = Event::MouseDown {
            x: client.x + plan_btn.x + 2,
            y: client.y + plan_btn.y + 2,
            button: MouseButton::Left,
        };
        intercept(&mut c, &ev).unwrap();
        with(|u| assert!(u.built));
        // 2) 选第 1 行，点 REVIEW / STAGE / APPLY。
        let row = row_rect(0, client.w as i32);
        let ev = Event::MouseDown {
            x: client.x + row.x + 4,
            y: client.y + row.y + 4,
            button: MouseButton::Left,
        };
        intercept(&mut c, &ev).unwrap();
        for btn in [Btn::Review, Btn::Stage, Btn::Apply] {
            let r = button_rects(client.w as i32)
                .into_iter()
                .find(|(b, _)| *b == btn)
                .unwrap()
                .1;
            let ev = Event::MouseDown {
                x: client.x + r.x + 2,
                y: client.y + r.y + 2,
                button: MouseButton::Left,
            };
            intercept(&mut c, &ev).unwrap();
        }
        with(|u| assert_eq!(u.batches[0].stage, Stage::Applied));
    }

    /// 设计快照：把更新中心真实像素导出 BMP，便于人工验收（默认忽略）。
    /// 用法：`HIBOS_SHOT=/tmp/uc.bmp cargo test --lib design_snapshot -- --ignored`
    #[test]
    #[ignore]
    fn design_snapshot() {
        fresh();
        let path = std::env::var("HIBOS_SHOT").unwrap_or_else(|_| "update-center.bmp".into());
        let mut c = Compositor::new(960, 600);
        let id = open(&mut c);
        with_mut(|u| {
            u.plan();
            let _ = u.transition(0, Stage::Reviewed);
            let _ = u.transition(0, Stage::Staged);
            let _ = u.transition(0, Stage::Applied);
            let _ = u.transition(0, Stage::Verified);
            let _ = u.transition(1, Stage::Reviewed);
            let _ = u.transition(1, Stage::Staged);
            u.set_auto(true);
            u.ai_review("先验证网络层");
            u.selected = 2;
        });
        c.focus(id);
        let frame = c.compose().clone();
        let n = super::super::bmp::save(&frame, &path).unwrap();
        let client_path = format!("{}.client.bmp", path);
        let cn = super::super::bmp::save(&c.window(id).unwrap().client, &client_path).unwrap();
        println!("snapshot {} bytes -> {}", n, path);
        println!("client   {} bytes -> {}", cn, client_path);
    }

    #[test]
    fn closing_window_clears_state_on_next_paint() {
        fresh();
        let mut c = Compositor::new(960, 600);
        let id = open(&mut c);
        c.close(id);
        paint(c.windows_mut());
        assert!(!is_open());
    }
}
