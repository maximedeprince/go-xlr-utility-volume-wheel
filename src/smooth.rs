//! Integration with Smooth (https://github.com/fursonek/smooth), a shell
//! that replaces the Windows taskbar with a floating bar and a "pill".
//!
//! Two things matter to us when it is running:
//!   * it takes the volume keys with a low-level hook of its own, so ours
//!     has to stay in front of it (see `hook.rs`);
//!   * it can show our volume in its pill, which beats stacking our OSD on
//!     top of its bar. Versions that don't know the message answer 0 and
//!     we fall back to our own OSD (see `osd.rs`).

use std::ffi::c_void;

use serde_json::json;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, HMONITOR, MONITOR_DEFAULTTONULL};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetWindowLongW, GetWindowRect, IsWindowVisible, SendMessageTimeoutW,
    GWL_EXSTYLE, SMTO_ABORTIFHUNG, SMTO_BLOCK, WM_COPYDATA, WS_EX_TRANSPARENT,
};

/// Hidden window that receives Smooth's messages. One per running copy.
const HOST_CLASS: PCWSTR = w!("SmoothShellHost");
/// The windows of the bar: per monitor, a click-through one covering the
/// whole screen and an input one cut to what is actually on it.
const BAR_CLASS: PCWSTR = w!("SmoothShell");

/// `dwData` of the message, "LEVE" — must match `level::MARK` in Smooth.
const LEVEL_MARK: usize = 0x4C45_5645;
/// Smooth answers from its message loop, normally in well under 1 ms. Past
/// this it is busy, and showing our own OSD beats showing nothing.
const ANSWER_TIMEOUT_MS: u32 = 150;

pub fn is_running() -> bool {
    windows_of(HOST_CLASS).next().is_some()
}

/// Asks Smooth to show `name` at `value` (0–1) in its pill. Returns `false`
/// when nobody did: Smooth isn't running, is too old to know the message,
/// has its volume keys switched off, or stepped aside for a game.
pub fn show_level(name: &str, value: f32) -> bool {
    let text = level_message(name, value);
    let data = COPYDATASTRUCT {
        dwData: LEVEL_MARK,
        cbData: text.len() as u32,
        lpData: text.as_ptr() as *mut c_void,
    };
    windows_of(HOST_CLASS).any(|host| {
        let mut answer = 0usize;
        // SAFETY: `data` and `text` outlive the call, which is synchronous;
        // the system copies the bytes into the other process.
        let sent = unsafe {
            SendMessageTimeoutW(
                host,
                WM_COPYDATA,
                WPARAM(0),
                LPARAM(&data as *const COPYDATASTRUCT as isize),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                ANSWER_TIMEOUT_MS,
                Some(&mut answer),
            )
        };
        sent.0 != 0 && answer == 1
    })
}

fn level_message(name: &str, value: f32) -> String {
    json!({ "name": name, "value": value.clamp(0.0, 1.0) }).to_string()
}

/// Where Smooth's bar is on `monitor`, so our OSD can stay clear of it.
/// `None` when there is no bar there or it is hidden.
pub fn bar_rect(monitor: HMONITOR) -> Option<RECT> {
    windows_of(BAR_CLASS).find_map(|hwnd| unsafe {
        let click_through = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0;
        if click_through
            || !IsWindowVisible(hwnd).as_bool()
            || MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) != monitor
        {
            return None;
        }
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).ok()?;
        Some(rect)
    })
}

/// Top-level windows of a class, front to back.
fn windows_of(class: PCWSTR) -> impl Iterator<Item = HWND> {
    let mut previous = HWND::default();
    std::iter::from_fn(move || {
        let found = unsafe { FindWindowExW(None, previous, class, None) }.ok()?;
        previous = found;
        Some(found)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_is_what_smooth_reads() {
        let v: serde_json::Value = serde_json::from_str(&level_message("Music", 0.5)).unwrap();
        assert_eq!(v, json!({ "name": "Music", "value": 0.5 }));
    }

    #[test]
    fn value_stays_in_range() {
        let v: serde_json::Value = serde_json::from_str(&level_message("Mic", 1.7)).unwrap();
        assert_eq!(v["value"], 1.0);
    }
}
