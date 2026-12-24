//! Windows 杂项：注册表、强调色、声音、剪贴板、打开链接。
use super::paint::Color;
use clockcola::ipc::wide;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Media::Audio::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn reg(path: &str, name: &str) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; 1024];
    let mut n = buf.len() as u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, wide(path).as_ptr(), wide(name).as_ptr(), RRF_RT_ANY, null_mut(), buf.as_mut_ptr() as _, &mut n)
    };
    (r == 0).then(|| {
        buf.truncate(n as usize);
        buf
    })
}
pub fn system_dark() -> bool {
    reg(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme").is_some_and(|b| b[..] == [0, 0, 0, 0])
}
/// Windows 强调色：(浅色 2, 浅色 1, 基准色, 深色 1)
pub fn accent() -> [Color; 4] {
    let p = reg(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent", "AccentPalette");
    match p {
        Some(b) if b.len() >= 32 => [1, 2, 3, 4].map(|i| 0xff000000 | (b[i * 4] as u32) << 16 | (b[i * 4 + 1] as u32) << 8 | b[i * 4 + 2] as u32),
        _ => [0xff60cdff, 0xff0093f9, 0xff0078d4, 0xff005fb8],
    }
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub fn autostart() -> bool {
    reg(RUN, "ClockCola").is_some()
}
pub fn set_autostart(on: bool) -> bool {
    unsafe {
        let name = wide("ClockCola");
        if on {
            let exe = std::env::current_exe().unwrap_or_default();
            let v = wide(&format!("\"{}\" --background", exe.display()));
            RegSetKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), name.as_ptr(), REG_SZ, v.as_ptr() as _, v.len() as u32 * 2) == 0
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), name.as_ptr()) == 0
        }
    }
}

/// 播放系统铃声；空名停止播放。
pub fn play(sound: &str, looped: bool) {
    unsafe {
        if sound.is_empty() {
            PlaySoundW(null(), null_mut(), 0);
            return;
        }
        let dir = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
        let f = wide(&format!(r"{dir}\Media\{sound}.wav"));
        PlaySoundW(f.as_ptr(), null_mut(), SND_FILENAME | SND_ASYNC | if looped { SND_LOOP } else { 0 });
    }
}

pub fn copy_text(owner: HWND, s: &str) -> bool {
    let w = wide(s);
    unsafe {
        if OpenClipboard(owner) == 0 {
            return false;
        }
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
        let mut ok = false;
        if !h.is_null() {
            std::ptr::copy_nonoverlapping(w.as_ptr(), GlobalLock(h) as *mut u16, w.len());
            GlobalUnlock(h);
            ok = !SetClipboardData(13, h).is_null(); // 13 = CF_UNICODETEXT
            if !ok {
                GlobalFree(h);
            }
        }
        CloseClipboard();
        ok
    }
}

/// 任务链接来自其他程序，只放行网页和待办类应用，避免借此启动任意程序。
pub fn link_allowed(url: &str) -> bool {
    let Some((scheme, _)) = url.split_once(':') else { return false };
    let s = scheme.to_lowercase();
    s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        && (["http", "https", "ms-todo"].contains(&s.as_str()) || (s.len() > 4 && s.ends_with("cola")))
}
pub fn open(target: &str) {
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(target).as_ptr(), null(), null(), SW_SHOWNORMAL) };
}
