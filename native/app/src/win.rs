//! The few Windows functions the app needs.
//!
//! Game rules: one press of the hotkey sends exactly ONE copy command (Ctrl+Alt+C) to the game. No game
//! memory is read, nothing is injected, nothing runs by itself.
use std::{ptr::null_mut, thread::sleep, time::Duration};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HGLOBAL, HWND, POINT, RECT},
    Graphics::Gdi::*,
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData},
        Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE},
        Ole::CF_UNICODETEXT,
        Threading::CreateMutexW,
    },
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VK_CONTROL, VK_MENU, VK_SHIFT,
        },
        Shell::{ShellExecuteW, SHGetKnownFolderPath, FOLDERID_Documents},
        WindowsAndMessaging::{FindWindowW, GetClientRect, GetCursorPos, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, MessageBoxW, SetForegroundWindow, ShowWindow, IsIconic, MB_ICONERROR, SW_RESTORE, SW_SHOWNORMAL},
    },
};

pub const GAME_TITLE: &str = "Path of Exile 2";

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

// ---------- Clipboard ----------

/// Another program can hold the clipboard for a moment.
fn with_clipboard<T>(f: impl FnOnce() -> T) -> Option<T> {
    for _ in 0..20 {
        if unsafe { OpenClipboard(null_mut()) } != 0 {
            let res = f();
            unsafe { CloseClipboard() };
            return Some(res);
        }
        sleep(Duration::from_millis(5));
    }
    None
}

pub fn clipboard_text() -> String {
    with_clipboard(|| unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT as u32) as HGLOBAL;
        let data = if handle.is_null() { null_mut() } else { GlobalLock(handle) as *const u16 as *mut u16 };
        if data.is_null() {
            return String::new();
        }
        let all = std::slice::from_raw_parts(data, GlobalSize(handle) / 2);
        let text = String::from_utf16_lossy(all.split(|c| *c == 0).next().unwrap_or(&[]));
        GlobalUnlock(handle);
        text
    })
    .unwrap_or_default()
}

pub fn set_clipboard_text(text: &str) -> bool {
    let data = wide(text);
    with_clipboard(|| unsafe {
        EmptyClipboard();
        let handle = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
        let target = if handle.is_null() { null_mut() } else { GlobalLock(handle) as *mut u16 };
        if target.is_null() {
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
        GlobalUnlock(handle);
        !SetClipboardData(CF_UNICODETEXT as u32, handle).is_null()
    })
    .unwrap_or(false)
}

// ---------- Item text from the game ----------

fn is_down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key as i32) < 0 }
}

pub fn alt_down() -> bool {
    is_down(VK_MENU)
}

/// Waits until all keys of the hotkey are up, and a moment longer for the game to notice it.
pub fn wait_for_release(hotkey: &str) {
    if std::env::var_os("LOOT_HELPER_TEST").is_some() {
        return;
    }
    let key = crate::hotkey::codes(hotkey).map_or(0, |(_, k)| k as u16);
    let start = std::time::Instant::now();
    let mut waited = false;
    while [VK_CONTROL, VK_MENU, VK_SHIFT, key].into_iter().any(|k| k != 0 && is_down(k)) && start.elapsed() < Duration::from_secs(3) {
        sleep(Duration::from_millis(10));
        waited = true;
    }
    if waited || game_in_front() {
        sleep(Duration::from_millis(100));
    }
}

/// The keys stay down for a moment here: if they come up at once, the game misses that Alt is up, and its card stays open.
const HOLD: (u16, bool) = (0, false);

/// One Ctrl+Alt+C: the game copies the item under the mouse, with the details of each modifier.
fn send_copy() {
    let (ctrl, alt) = (is_down(VK_CONTROL), is_down(VK_MENU));
    let mut keys: Vec<(u16, bool)> = Vec::new();
    if !ctrl {
        keys.push((VK_CONTROL, false));
    }
    if !alt {
        keys.push((VK_MENU, false));
    }
    keys.extend([(b'C' as u16, false), HOLD, (b'C' as u16, true)]);
    if !alt {
        keys.push((VK_MENU, true));
    }
    if !ctrl {
        keys.push((VK_CONTROL, true));
    }
    for (key, up) in keys {
        if (key, up) == HOLD {
            sleep(Duration::from_millis(100));
            continue;
        }
        let scan = unsafe { MapVirtualKeyW(u32::from(key), MAPVK_VK_TO_VSC) } as u16;
        let ki = KEYBDINPUT { wVk: key, wScan: scan, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 };
        let input = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } };
        unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
    }
}

pub fn foreground_title() -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(GetForegroundWindow(), buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn game_in_front() -> bool {
    foreground_title() == GAME_TITLE
}

fn own_window_in_front() -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    pid == std::process::id()
}

/// Changes to the game's window; no input to the game.
pub fn focus_game() -> bool {
    unsafe {
        let w = FindWindowW(null_mut(), wide(GAME_TITLE).as_ptr());
        !w.is_null() && SetForegroundWindow(w) != 0
    }
}

/// Game in front: sends ONE copy command, waits for the text and restores the previous clipboard.
/// Otherwise (an item copied by hand): reads the clipboard as it is.
pub fn read_item_text(log: &dyn Fn(&str)) -> String {
    // Tests check the item in this file: no key goes to a game, and the clipboard stays as it is.
    if let Some(file) = std::env::var_os("LOOT_HELPER_TEST_ITEM") {
        return std::fs::read_to_string(file).unwrap_or_default();
    }
    let mut in_game = game_in_front();
    if !in_game && (own_window_in_front() || unsafe { GetForegroundWindow() }.is_null()) && focus_game() {
        for _ in 0..15 {
            sleep(Duration::from_millis(20));
            in_game = game_in_front();
            if in_game {
                break;
            }
        }
    }
    if !in_game {
        log("hotkey without the game in front: the clipboard is read as it is");
        return clipboard_text();
    }
    let previous = clipboard_text();
    set_clipboard_text("");
    send_copy();
    let mut text = String::new();
    // The game answers after a few milliseconds.
    for _ in 0..50 {
        sleep(Duration::from_millis(10));
        text = clipboard_text();
        if !text.is_empty() {
            break;
        }
    }
    set_clipboard_text(&previous);
    text
}

// ---------- Screen ----------

pub fn cursor() -> (f32, f32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    (p.x as f32, p.y as f32)
}

/// The usable area (left, top, width, height) of the screen at this point, in pixels, and its scale (1.0 = 100 %).
pub fn screen_at(x: f32, y: f32) -> ([f32; 4], f32) {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: x as i32, y: y as i32 }, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        let (mut dpi, mut dpi_y) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        let RECT { left, top, right, bottom } = info.rcWork;
        ([left as f32, top as f32, (right - left) as f32, (bottom - top) as f32], dpi as f32 / 96.0)
    }
}

/// Place of the item the hotkey is about: the mouse.
pub fn item_place() -> (f32, f32) {
    let test = std::env::var("LOOT_HELPER_TEST_MOUSE").ok();
    let place = test.as_deref().and_then(|t| t.split_once(',')).and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)));
    place.unwrap_or_else(cursor)
}

/// The picture of the game on the screen (left, top, width, height); without a game window the whole screen.
pub fn game_area(at: (f32, f32)) -> [f32; 4] {
    let title = std::env::var("LOOT_HELPER_TEST_GAME").unwrap_or(GAME_TITLE.into());
    unsafe {
        let w = FindWindowW(null_mut(), wide(&title).as_ptr());
        let mut size: RECT = std::mem::zeroed();
        let mut from = POINT { x: 0, y: 0 };
        if !w.is_null() && IsIconic(w) == 0 && GetClientRect(w, &mut size) != 0 && ClientToScreen(w, &mut from) != 0 && size.bottom >= 480 {
            let area = [from.x as f32, from.y as f32, size.right as f32, size.bottom as f32];
            if at.0 >= area[0] && at.1 >= area[1] && at.0 < area[0] + area[2] && at.1 < area[1] + area[3] {
                return area;
            }
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(POINT { x: at.0 as i32, y: at.1 as i32 }, MONITOR_DEFAULTTONEAREST), &mut info);
        let RECT { left, top, right, bottom } = info.rcMonitor;
        [left as f32, top as f32, (right - left) as f32, (bottom - top) as f32]
    }
}

/// A small copy of this part of the screen: the brightness of each pixel, only in memory.
pub fn small_picture(area: [f32; 4], width: usize, height: usize) -> Option<Vec<u8>> {
    unsafe {
        let screen = GetDC(null_mut());
        let memory = CreateCompatibleDC(screen);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width as i32, biHeight: -(height as i32), biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mut res = None;
        if !bitmap.is_null() && !bits.is_null() {
            let old = SelectObject(memory, bitmap);
            SetStretchBltMode(memory, HALFTONE);
            SetBrushOrgEx(memory, 0, 0, null_mut());
            let [x, y, w, h] = area.map(|v| v as i32);
            if StretchBlt(memory, 0, 0, width as i32, height as i32, screen, x, y, w, h, SRCCOPY) != 0 {
                GdiFlush();
                let pixels = std::slice::from_raw_parts(bits as *const [u8; 4], width * height);
                res = Some(pixels.iter().map(|p| p[0].max(p[1]).max(p[2])).collect());
            }
            SelectObject(memory, old);
            DeleteObject(bitmap);
        }
        DeleteDC(memory);
        ReleaseDC(null_mut(), screen);
        res
    }
}

// ---------- Programs and folders ----------

/// Opens a web address or a folder with the program Windows uses for it.
pub fn open(target: &str) {
    let folder = std::path::Path::new(target).is_dir();
    // Never start a program: only https addresses and existing folders.
    if !(target.starts_with("https://") || folder) || std::env::var_os("LOOT_HELPER_TEST").is_some() {
        return;
    }
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(target).as_ptr(), null_mut(), null_mut(), SW_SHOWNORMAL) };
}

pub fn documents() -> std::path::PathBuf {
    unsafe {
        let mut path = null_mut();
        if SHGetKnownFolderPath(&FOLDERID_Documents, 0, null_mut(), &mut path) != 0 {
            return std::path::PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Documents");
        }
        let len = (0..).take_while(|i| *path.add(*i) != 0).count();
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(path, len));
        windows_sys::Win32::System::Com::CoTaskMemFree(path as _);
        text.into()
    }
}

pub fn error_box(text: &str) {
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("PoE2 Loot Helper").as_ptr(), MB_ICONERROR) };
}

/// SHA-256 in hexadecimal, calculated by Windows.
pub fn sha256(data: &[u8]) -> Option<String> {
    use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut hash = [0u8; 32];
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, null_mut(), 0, data.as_ptr() as _, u32::try_from(data.len()).ok()?, hash.as_mut_ptr(), 32) };
    (status == 0).then(|| hash.iter().map(|b| format!("{b:02x}")).collect())
}

/// Unpacks a zip with the tar of Windows, without a window.
pub fn unpack(zip: &std::path::Path, to: &std::path::Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let tar = std::path::Path::new(&std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32\\tar.exe");
    let out = std::process::Command::new(tar).arg("-xf").arg(zip).arg("-C").arg(to).creation_flags(0x0800_0000).output();
    match out {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(format!("The new version could not be unpacked: {}", String::from_utf8_lossy(&o.stderr).trim())),
        Err(e) => Err(format!("The new version could not be unpacked: {e}")),
    }
}

/// False if the app already runs, also after this many seconds; then its window comes to the front.
pub fn first_instance(title: &str, wait: u32) -> bool {
    for _ in 0..wait * 10 {
        if unsafe { instance() } {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    unsafe {
        if instance() {
            return true;
        }
        show_window(FindWindowW(null_mut(), wide(title).as_ptr()));
        false
    }
}

unsafe fn instance() -> bool {
    unsafe {
        let handle = CreateMutexW(null_mut(), 1, wide("PoE2LootHelperRunning").as_ptr());
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return true; // kept until the process ends
        }
        CloseHandle(handle);
        false
    }
}

pub fn show_window(w: HWND) {
    unsafe {
        if !w.is_null() {
            if IsIconic(w) != 0 {
                ShowWindow(w, SW_RESTORE);
            }
            SetForegroundWindow(w);
        }
    }
}

pub fn find_window(title: &str) -> HWND {
    unsafe { FindWindowW(null_mut(), wide(title).as_ptr()) }
}

/// The program's icon for the title in the task bar.
pub fn set_icon(w: HWND) {
    use windows_sys::Win32::{System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*};
    unsafe {
        for (kind, size) in [(ICON_BIG, 32), (ICON_SMALL, 16)] {
            let icon = LoadImageW(GetModuleHandleW(null_mut()), 1 as _, IMAGE_ICON, size, size, LR_SHARED);
            if !w.is_null() && !icon.is_null() {
                SendMessageW(w, WM_SETICON, kind as usize, icon as isize);
            }
        }
    }
}
