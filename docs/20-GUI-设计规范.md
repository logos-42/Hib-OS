# 20 - GUI 设计规范

> 适用范围：`kernel/gui/*`（Compositor / Window / Widget / Surface / 桌面外壳 / 工作区 / 命令板 / 更新中心）。
> 目标不是"再画一套皮肤"，而是让**同一份像素**在 ANSI 预览、BMP 快照和真实窗口里完全一致。

---

## 一、设计原则

| 原则 | 含义 | 落地 |
|---|---|---|
| **AI 原生** | 界面上每个动作都能被模型理解与复述 | 动作统一落为 `act <channel> ...` 或 shell 命令，UI 只是入口 |
| **可审计** | 用户能看见"谁改了什么、改到哪一步" | 更新中心有批次表 + 审计日志；命令板执行前显示等价命令 |
| **可回滚** | 任何批量操作都有单步边界 | 批次状态机 `PROPOSED → … → VERIFIED`，任一非初始态可 `ROLLBACK` |
| **像素一致** | 预览 ≠ 另一套代码 | 所有绘制走 `Surface`，`gui shot` 与 `gui run` 同一帧缓冲 |
| **事件驱动** | 不轮询、不空转 | `init_event_subscription` + `refresh_live_if_dirty`，一帧一次合成 |
| **克制** | 低饱和深色、少装饰、信息优先 | 无阴影渐变滥用，强调色只用于状态与焦点 |

---

## 二、视觉系统（Design Tokens）

### 2.1 色板

来源：`kernel/gui/surface.rs::palette`（Catppuccin Mocha 派生，低饱和深色）。

| Token | 值 | 用途 |
|---|---|---|
| `CRUST` | `#0B0B12` | 最深底（禁用按钮、凹陷槽） |
| `MANTLE` | `#181825` | 次深底（面板、弹出层） |
| `BASE` | `#11111B` | 窗口客户区底色 |
| `SURFACE0` | `#313244` | 卡片/按钮默认底 |
| `SURFACE1` | `#45475A` | 悬停/描边 |
| `OVERLAY0` | `#6C7086` | 禁用文字、次级标签 |
| `OVERLAY1` | `#7F849C` | 序号、弱提示 |
| `SUBTEXT0` | `#A6ADC8` | 正文次要信息 |
| `TEXT` | `#CDD6F4` | 正文主色 |
| `TEAL` | `#94E2D5` | **主强调色**（焦点、更新中心、进度） |
| `BLUE` | `#89B4FA` | 信息/已审查 |
| `MAUVE` | `#CBA6F7` | 已暂存 |
| `YELLOW` | `#F9E2AF` | 已应用/中风险 |
| `GREEN` | `#A6E3A1` | 已验证/成功/自动模式 |
| `RED` | `#F38BA8` | 高风险/回滚/错误 |
| `PEACH` | `#FAB387` | 提醒 |
| `PINK` | `#F5C2E7` | 装饰性高亮 |

半透明用法：`argb(alpha, r, g, b)`，如选中行 `argb(70,0,0,0)`、激活按钮 `argb(90,0xa6,0xe3,0xa1)`。

### 2.2 字体与字号阶梯

字体由 `kernel/gui/font.rs` 运行时加载系统字体（fontdue 光栅化），失败回退 8×12 内置字形；中文回退由雅黑族承担。

| 层级 | 字号 (px) | 典型用途 |
|---|---|---|
| Display | 13.0 | 窗口内大标题（`BATCH PLAN`） |
| Body | 10.5 | 列表主文本、按钮标签 |
| Body-sm | 10.0 | 摘要、数值 |
| Caption | 9.5 | 日志、按钮小字 |
| Label | 9.0 | 列头、状态胶囊 |

规则：

- 字号 `< 9.0` 不再新增；中文标签不小于 9.5。
- 一行内所有字符共享同一基线（`font::draw_text` 用全局 ascent 计算 baseline）。
- 水平推进保留亚像素小数，落笔时取整，避免小字号下长串越写越挤。

### 2.3 间距 / 圆角 / 描边

| Token | 值 | 说明 |
|---|---|---|
| `GRID` | 64px | 桌面图标网格 |
| `PAD` | 14–16px | 窗口内边距（更新中心 14，正文规范 16） |
| `ROW_H` | 22px | 列表行高 |
| `BTN_H` | 22px | 按钮高度 |
| `GAP` | 6px | 按钮间距 |
| Radius S | 3px | 进度条 |
| Radius M | 4–5px | 行高亮、按钮 |
| Radius L | 7px | 状态胶囊 |
| Border | 1px | 窗口边框、按钮描边 |

### 2.4 层级（z 序）

合成顺序由 `Compositor::compose()` 固定：

```
壁纸 → 窗口（非焦点 → 焦点）→ 全屏工作区 → 光标
     → 命令板 → 桌面外壳（Dock / 启动台 / 状态菜单 / 顶栏）→ AI 浮层
```

规则：**焦点窗口永远最后画**；浮层类（命令板、启动台、状态菜单、AI 浮层）压在所有窗口之上；更新中心是普通窗口，遵循同一 z 序与焦点规则。

### 2.5 屏幕与窗口几何

| 项 | 值 |
|---|---|
| 默认屏幕 | 960 × 600 |
| 顶栏 | 20px（`TOPBAR_H`） |
| Dock | 56px（`DOCK_H`），底部居中 |
| 窗口标题栏 | 28px（`TITLEBAR_H`） |
| 窗口边框 | 1px（`BORDER`） |
| 客户区原点 | `(x + BORDER, y + TITLEBAR_H)` |
| 更新中心初始尺寸 | 640 × 470 |

---

## 三、组件规范

### 3.1 窗口（Window）

- 标题栏：左标题 + 右侧三色交通灯（关闭/最小化/最大化），高度 28。
- 焦点窗口标题栏使用强调色描边，非焦点降低饱和。
- 拖动标题栏移动，边缘/角落 8px 内命中缩放。
- 客户区内容由 `AppState::paint(&mut client)` 或独立模块（更新中心）每帧重绘。

### 3.2 按钮

| 状态 | 底色 | 文字 |
|---|---|---|
| 默认 | `SURFACE0` + `SURFACE1` 描边 | `TEXT` |
| 悬停 | `SURFACE1` | `TEXT` |
| 主操作 | `SURFACE0` + `TEAL` 文字 | `TEAL` |
| 激活（开关型） | `argb(90, GREEN)` | `GREEN` |
| 禁用 | `CRUST` + `SURFACE0` 描边 | `OVERLAY0` |

按钮文字水平居中，最小内边距 3px；同组按钮等宽对齐（更新中心每行 5 × 88px）。

### 3.3 列表行

- 行高 22，选中行填充 `SURFACE0` 圆角 4，并在左侧画 2px 强调色竖条。
- 列：序号 / 标题 / 风险 / 变更行数 / 文件数 / 状态胶囊。
- 数值列右对齐，右边界统一，避免参差。

### 3.4 状态胶囊（Chip）

圆角 7、`argb(70,0,0,0)` 底、状态色 1px 描边、状态色文字，居中。

### 3.5 进度条

- 高 6，圆角 3，按批次等分，段间 3px。
- 每段颜色 = 该批次状态色；未开始为 `SURFACE0`。

### 3.6 命令面板（`⌘K`）

- 居中浮层，宽约屏宽 60%，最大 8 条结果。
- 分组：`ACTION` / `APP` / `CHANNEL` / `UPDATE`。
- 每条显示标题 + 等价命令（hint），回车执行；执行结果写回面板底部一行。
- 隐藏入口：`⌘K`、`⌘Space`、`Ctrl+K`。

字号阶梯（真实字体，比例字形 —— 输入小写就显示小写）：

| 元素 | 字号 | 说明 |
|---|---|---|
| 查询行 | 17px | 最重，带 2px 强调色光标 |
| 结果标题 | 12px | 选中行提亮为 `TEXT` |
| 等价命令 hint | 10px | 右对齐，Mauve 高亮 |
| 页脚提示 | 9px | 左操作提示 / 右 `HIB COMMAND` |

垂直居中按**墨迹**而不是行框算：实测墨迹顶边在 `y + 0.34*px`、墨迹高约 `px`，
落笔点 = `top + h/2 - 0.84*px`。用行框会在 17px 查询行上整体下沉、超出面板。

### 3.7 桌面外壳

- 顶栏：左侧品牌标志（1px 描边方框 + 中心点）+ `HIB-OS` 字标；AI token 速率仅在 `>0` 时追加，空闲不占位。右侧图标（搜索/音量/蓝牙/电量/时钟）与状态菜单。
- Dock：底部居中，图标 + 标签，运行中应用带指示点。
- 启动台：全屏网格，遮罩压暗桌面。
- 状态菜单：音量、静音、蓝牙等瞬时开关。

#### 3.7.1 桌面图标

顺序与 Dock 完全一致（日历 / 备忘录 / 图书 / 文件 / 对话 / 任务 / 设置），
AI 生成的 app 追加在右侧：

| 元素 | 规范 |
|---|---|
| 方块 | 32×32，圆角 7，常态 `0xFF1E222E` + `0xFF32384A` 描边 |
| 字形 | 16×16 线性字形，居中（左右各留 8px）；`PageKind → Glyph` 一一对应 |
| AI app 字形 | `Glyph::App`（带标题栏的窗口），**不复用**启动台点阵 |
| 标签 | 方块下 1px 居中，9.5px 真实字体，最多 8 字符 |
| 标签描边 | 四周 1px 近黑描边，再填浅色字 —— 壁纸可能是亮色（太阳、天空） |
| 命中区 | 方块 + 下方 14px 标签带，点名字也能打开 |
| 选中 / 拖拽 | 底色提亮 + `0xFF8B9CF5` 强调色描边 |

**锚点：左上角起排**（`MARGIN_X=28`、顶栏下 `MARGIN_Y=24`），不是水平居中。
桌面图标是稳定的入口列表，居中会随图标数量整体左右跳动；左上起排也让右侧留给
壁纸焦点与后续组件。一行放不下时按屏幕宽度自动换行，行内继续左对齐。

### 3.8 全屏页面（Workspace）

打开桌面图标 / Dock 图标后展开的全屏语义页面，版式固定为四段：

```
┌ 页头 ─────────────────────────────────────────────┐
│ PAGE TITLE  20px                                   │
│ tagline 10px muted      ESC desktop  ←/→  ⌘K 9px   │
│ ──── 强调色 2px（140px 宽）                        │
├ 内容卡片（圆角 10，高度随内容，最小 120）────────┤
│ label         value        ← \t 分隔的两列         │
│ label         value                                │
│                                                    │
├ 页脚 ─────────────────────────────────────────────┤
│ PAGE                                       N rows  │
└────────────────────────────────────────────────────┘
```

规则：

1. **卡片高度跟内容走**。固定满高会让只有一两行的页面（设置 / 文件）出现一大片死白，看起来像渲染没跑完。
2. **标签 / 数值两列用固定 x**（`\t` 分隔，数值列 `card.x + 232`）。正文字体是比例字体，靠空格对齐必然歪。
3. **页脚必须整条在 Dock 之上**（`h - PAGE_FOOT - DOCK_H`）。Dock 是浮层，压住页脚会像画歪了。
4. 页面底色 `0xFF14151D`，卡片 `0xFF1B1D27` + `0xFF272B3A` 描边，与桌面拉开一档。
5. 日历页不走文本行：按固定列宽（36px）逐格绘制真实月历，今天用胶囊底色 + 强调色数字。
6. 数据全部来自真实内核（agent 进程表 / 权限管理器 / VFS 根目录 / AI 生成物 / docs 目录 / 系统时钟），空数据如实说明（`empty (cold boot)` / `nothing yet`），不放假示例。

### 3.9 AI 浮层

右键桌面空白处唤起，全宽输入条；提交后走 `act ai/...` 或自然语言意图解析，结果以通知或窗口呈现。

---

## 四、交互模型

### 4.1 三条通道，同一语义

| 通道 | 入口 | 例子 |
|---|---|---|
| 指针 | 点击行/按钮 | 选中批次 → `STAGE` |
| 键盘 | 焦点窗口内按键 | `↑↓` 选择、`Enter` 推进 |
| 指令 | shell / 命令板 / AI | `update stage 03`、`act system/update stage 03` |

原则：**GUI 动作必须能等价表达为一条命令**，反之亦然；不允许只有界面能触发的隐藏状态。

### 4.2 焦点与命中

- `hit_test` 自上而下，先命中焦点窗口。
- 浮层打开时优先消费事件（命令板 > 更新中心 > 窗口路由）。
- 全局快捷键不被窗口吃掉：`⌘K`、`⌘Space`、`⌘Tab`、`Ctrl+Alt+T`。

### 4.3 快捷键

| 键 | 作用 |
|---|---|
| `⌘K` / `Ctrl+K` | 打开/关闭命令面板 |
| `⌘Tab` | 切换窗口 |
| `Ctrl+Alt+T` | 打开终端 |
| `Esc` | 关闭浮层/退出全屏工作区 |
| `↑ ↓` | 列表选择 |
| `Enter` | 执行选中项/推进批次 |
| `P / A / R / V / I` | 更新中心：规划 / 自动 / 回滚 / 验证 / AI 审查 |

---

## 五、更新中心（Update Center）

### 5.1 为什么分批

一次性升级无法定位问题、无法局部回滚、AI 无法在中间步骤介入。因此一次升级拆成**细粒度批次**：每批 ≤ 3 个文件、变更量小、有独立风险等级与验证步骤。

### 5.2 状态机

```
PROPOSED ──REVIEW──► REVIEWED ──STAGE──► STAGED ──APPLY──► APPLIED
                                                      │         │
                                                      │      VERIFY
                                                      │         ▼
                                                      └───► VERIFIED
STAGED / APPLIED / VERIFIED ──ROLLBACK──► ROLLED BACK ──STAGE──► STAGED
```

- 拒绝跳跃（如 `PROPOSED → APPLIED`），返回明确错误。
- `ROLLED BACK` 可重新 `STAGE`。
- 自动模式：某批 `VERIFIED` 后自动把下一批预置为 `STAGED`（只预置，不代签验证）。

### 5.3 计划批次（示例，9 批）

| ID | 区域 | 文件 | 风险 |
|---|---|---|---|
| 01 | kernel | `fiber.rs` | 中 |
| 02 | gui | `palette.rs` | 低 |
| 03 | gui | `update_center.rs` | 低 |
| 04 | shell | `topbar.rs` | 低 |
| 05 | shell | `dock.rs` | 中 |
| 06 | gui | `ai_overlay.rs` + `intent.rs` | 中 |
| 07 | net | `net/mod.rs` + `tcp.rs` | 高 |
| 08 | fs | `vfs.rs` | 高 |
| 09 | docs | `20-GUI-设计规范.md` | 低 |

### 5.4 窗口布局

```
 标题栏：UPDATE CENTER            （客户端内不再重复标题）
┌ BATCH PLAN ────────────────────────── AUTO ON ┐
│ 9 batches · 1 verified · … · plan built       │
│ ▰▰▰▰▰▰▱▱▱  (每批一段，颜色=状态)              │
│ ID  BATCH              RISK  +LOC FILES STAGE │
│ 01  host fiber …       MED    120    1  [✓]   │
│ …                                             │
│ [PLAN][REVIEW][STAGE][APPLY][VERIFY]          │
│ [ROLLBACK][APPLY ALL][AUTO][AI REVIEW][CLOSE] │
│ ┌ AUDIT LOG ──────────────────────────────┐   │
│ │ › 03 update center · STAGED -> APPLIED …│   │
│ │ ….… 5 行，填满窗口底部 ……                │   │
│ │ ── LAST ▸ review 03 · act …             │   │
│ └─────────────────────────────────────────┘   │
└───────────────────────────────────────────────┘
```

### 5.5 指令集

```text
update status | list | log | plan | reset
update next | apply-all
update review|stage|apply|verify|rollback <id>
update auto [on|off]
update ai [意图描述]
update open | close
```

`gui update ...` 与 `update ...` 完全等价；命令板提供同样四条入口。

### 5.6 诚实边界

本模块是**规划器 + 审计日志 + 状态机**：每次迁移记录对应的 `act system/update <step> <id>`，但真正的代码替换仍由 shell/通道执行。界面不伪造"升级已完成"。

---

## 六、与代码的映射

| 设计项 | 实现 |
|---|---|
| 合成与 z 序 | `kernel/gui/compositor.rs::compose` |
| 窗口/命中/客户区 | `kernel/gui/window.rs` |
| 绘制原语与色板 | `kernel/gui/surface.rs` |
| 字体与字号 | `kernel/gui/font.rs`、`text_render.rs` |
| 输入路由 | `kernel/gui/input.rs::dispatch` |
| 命令面板 | `kernel/gui/palette.rs`（模块名 `command_palette`） |
| 桌面外壳 | `kernel/gui/desktop_shell/*` |
| 桌面图标（字形/标签/命中/换行） | `kernel/gui/desktop_shell/desktop_grid.rs` |
| 线性图标集（含 `Glyph::App`） | `kernel/gui/desktop_shell/glyphs.rs` |
| 全屏页面版式 | `kernel/gui/workspace.rs`（`draw` / `content_height` / `draw_calendar` / `draw_page_footer`） |
| 更新中心 | `kernel/gui/update_center.rs` |
| shell 入口 | `kernel/shell.rs::cmd_update` / `cmd_gui` |

---

## 七、路线图

**P0（已完成）**

- 窗口/合成/命中/真字体渲染
- 桌面外壳（顶栏 + Dock + 启动台 + 状态菜单）
- 命令面板（`⌘K`）
- 更新中心（分批状态机 + 按钮 + 指令 + 审计）
- 桌面图标（矢量字形 + 下方标签 + 描边可读性 + 自动换行）
- 全屏页面（页头 / 自适应卡片 / 两列对齐 / 页脚 / 真实月历）

**P1（下一步）**

- 更新批次改为从真实 `git diff` / 构建产物生成，而不是静态示例表
- 每批附"验证命令"，`VERIFY` 真正执行并回填结果
- 通知中心接入更新事件（开始/失败/回滚）
- 窗口内联编辑器支持把 `Effect::Command` 立即回灌到当前会话

**P2（远期）**

- 主题系统导出/导入（JSON token）
- 多显示器与 DPI 缩放
- 无障碍：键盘全路径 + 高对比主题
- 更新通道分级（stable / beta / nightly）与签名校验

---

## 八、验收

1. `cargo check --all-targets --features gui` 通过。
2. `cargo test --lib gui:: -- --test-threads=1` 全绿。
3. 像素快照（三种，均默认 `#[ignore]`）：
   - 更新中心：`HIBOS_SHOT=/tmp/uc.bmp cargo test --lib design_snapshot -- --ignored`
   - 桌面：`HIBOS_SHOT=/tmp/desk.bmp cargo test --lib desktop_snapshot -- --ignored`
   - 全屏页面：`HIBOS_PAGE=calendar HIBOS_SHOT=/tmp/pg.bmp cargo test --lib page_snapshot -- --ignored`
   （`HIBOS_PAGE` 取 `calendar|notes|books|files|conversation|tasks|settings`）

   人工检查版式、对齐、对比度，以及"壁纸是亮色时图标标签是否仍可读"。
4. 交互回归：点击行 → 按钮推进 → 日志出现 `act system/update ...`；指令通道得到同样状态。
5. 回滚：任一非初始态执行 `ROLLBACK` 后状态为 `ROLLED BACK`，可再次 `STAGE`。
