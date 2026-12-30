//! "Start with Windows": the per-user Run key, the same switch Task Manager and Settings show under startup apps.

use std::ptr;

use windows_sys::{
    core::PCWSTR,
    w,
    Win32::{Foundation::ERROR_SUCCESS, System::Registry::*},
};

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where Windows keeps that an entry was switched off in Task Manager or Settings.
const APPROVED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const NAME: PCWSTR = w!("Wisp");

/// Whether Windows starts this copy of the app at sign-in.
pub fn is_on() -> bool {
    get(RUN, NAME, RRF_RT_REG_SZ).is_some_and(|b| b == command()) && !switched_off(NAME)
}

pub fn set(on: bool) -> Result<(), String> {
    set_as(NAME, on)
}

fn set_as(name: PCWSTR, on: bool) -> Result<(), String> {
    // SAFETY: null-terminated names, and a buffer with its size in bytes.
    let r = unsafe {
        // the switch in Task Manager would win over the entry
        RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, name);
        if on {
            let c = command();
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN, name, REG_SZ, c.as_ptr().cast(), c.len() as u32)
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, name)
        }
    };
    if r == ERROR_SUCCESS || (!on && get(RUN, name, RRF_RT_REG_SZ).is_none()) { Ok(()) } else { Err(format!("Cannot change the startup setting (error {r}).")) }
}

fn switched_off(name: PCWSTR) -> bool {
    get(APPROVED, name, RRF_RT_REG_BINARY).is_some_and(|b| b.first().is_some_and(|x| x & 1 == 1))
}

/// The quoted path of this exe, as null-terminated UTF-16 bytes.
fn command() -> Vec<u8> {
    let exe = std::env::current_exe().unwrap_or_default();
    format!("\"{}\"\0", exe.display()).encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn get(key: PCWSTR, name: PCWSTR, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; 2048];
    let mut n = buf.len() as u32;
    // SAFETY: null-terminated names, and a buffer with its size in bytes.
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, kind, ptr::null_mut(), buf.as_mut_ptr().cast(), &mut n) };
    (r == ERROR_SUCCESS).then(|| {
        buf.truncate(n as usize);
        buf
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Under another name, so the real setting is not touched.
    #[test]
    fn on_and_off() {
        let name = w!("Wisp test");
        set_as(name, true).unwrap();
        let on = get(RUN, name, RRF_RT_REG_SZ);
        set_as(name, false).unwrap();
        assert_eq!(on, Some(command()));
        assert_eq!(get(RUN, name, RRF_RT_REG_SZ), None);
        set_as(name, false).unwrap(); // already off
    }
}
