//! 备忘录存储 —— 桌面「备忘录」页面与 NOTES 应用共用的真实数据源。
//!
//! 这里只保存用户真正敲进去的内容，不预置示例数据。应用（`gui::apps`）
//! 回车时调用 [`add`]，桌面页面读取 [`list`] / [`count`]，两边看到的是同一份数据。

use std::sync::{Mutex, OnceLock};

/// 单条备忘录最多保留的字符数，避免一行撑爆界面。
pub const MAX_LEN: usize = 160;

fn store() -> &'static Mutex<Vec<String>> {
    static NOTES: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    NOTES.get_or_init(|| Mutex::new(Vec::new()))
}

/// 追加一条备忘录；空行忽略，超长截断。
pub fn add(text: &str) {
    let line: String = text.trim().chars().take(MAX_LEN).collect();
    if line.is_empty() {
        return;
    }
    let mut notes = store().lock().unwrap_or_else(|e| e.into_inner());
    notes.push(line);
    // 只保留最近 200 条，与 NOTES 应用的窗口行数上限一致。
    if notes.len() > 200 {
        let drop = notes.len() - 200;
        notes.drain(0..drop);
    }
}

/// 全部备忘录（按写入顺序）。
pub fn list() -> Vec<String> {
    store().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// 备忘录条数。
pub fn count() -> usize {
    store().lock().unwrap_or_else(|e| e.into_inner()).len()
}

/// 清空（供设置页 / 测试使用）。
pub fn clear() {
    store().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_lines_are_ignored() {
        clear();
        add("   ");
        assert_eq!(count(), 0);
        add("buy milk");
        assert_eq!(list(), vec!["buy milk".to_string()]);
        clear();
    }
}
