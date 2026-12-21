//! Reading the Windows registry.
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::Registry::*;

/// Keys are written as "HKCU\Software\..." or "HKLM\SOFTWARE\...".
pub trait Registry {
    /// A text value; None if the key or the value does not exist.
    fn text(&self, key: &str, name: &str) -> Option<String>;
    /// Names of the keys directly below.
    fn subkeys(&self, key: &str) -> Vec<String>;
}

pub struct WindowsRegistry;

struct Key(HKEY);

impl Key {
    fn open(path: &str) -> Option<Key> {
        let (root, rest) = path.split_once('\\')?;
        let root = if root == "HKCU" { HKEY_CURRENT_USER } else { HKEY_LOCAL_MACHINE };
        let mut key = null_mut();
        // SAFETY: the texts end with 0, and `key` is only used after success.
        let status = unsafe { RegOpenKeyExW(root, wide(rest).as_ptr(), 0, KEY_READ | KEY_WOW64_64KEY, &mut key) };
        (status == 0).then_some(Key(key))
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the key was opened by `open` and is closed only here.
        unsafe { RegCloseKey(self.0) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

impl Registry for WindowsRegistry {
    fn text(&self, key: &str, name: &str) -> Option<String> {
        let key = Key::open(key)?;
        let name = wide(name);
        let mut buf = [0u16; 2048];
        let mut bytes = size_of_val(&buf) as u32;
        // SAFETY: `bytes` is the size of `buf`. Longer texts give an error.
        let status = unsafe { RegGetValueW(key.0, null(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr().cast(), &mut bytes) };
        let end = buf.iter().position(|&c| c == 0)?;
        (status == 0).then(|| String::from_utf16_lossy(&buf[..end]).trim().to_string())
    }

    fn subkeys(&self, key: &str) -> Vec<String> {
        let Some(key) = Key::open(key) else { return Vec::new() };
        let next = |i| {
            let mut buf = [0u16; 256]; // the longest name of a key has 255 characters
            let mut len = buf.len() as u32;
            // SAFETY: `len` is the size of `buf`.
            let status = unsafe { RegEnumKeyExW(key.0, i, buf.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), null_mut()) };
            (status == 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
        };
        (0..).map_while(next).collect()
    }
}
