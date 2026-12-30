//! Puts text on the clipboard and presses Ctrl+V in the focused window.

use std::{ptr, thread, time::Duration};

use windows_sys::Win32::{
    Foundation::{GlobalFree, HWND},
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
    },
    UI::Input::KeyboardAndMouse::*,
};

const CF_UNICODETEXT: u32 = 13;

/// `owner`: a window of the calling thread.
pub fn paste(owner: HWND, text: &str) -> Result<(), String> {
    set_clipboard(owner, text)?;
    // modifiers still held from the hotkey would turn Ctrl+V into another shortcut
    let mut keys = Vec::new();
    for vk in [VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN] {
        // SAFETY: no memory involved.
        if unsafe { GetAsyncKeyState(i32::from(vk)) } < 0 {
            keys.push(key(vk, true));
        }
    }
    keys.extend([key(VK_CONTROL, false), key(VK_V, false), key(VK_V, true), key(VK_CONTROL, true)]);
    // SAFETY: a valid slice of INPUTs and their size.
    let sent = unsafe { SendInput(keys.len() as u32, keys.as_ptr(), size_of::<INPUT>() as i32) };
    if sent as usize != keys.len() {
        return Err("Windows blocked the paste. The text is on the clipboard: press Ctrl+V.".into());
    }
    Ok(())
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let ki = KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

fn set_clipboard(owner: HWND, text: &str) -> Result<(), String> {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: the block is as large as the text copied into it, and belongs to the clipboard once SetClipboardData
    // succeeds (freed here only if it does not).
    unsafe {
        // another program may have the clipboard open for a moment
        if !(0..20).any(|i| {
            if i > 0 {
                thread::sleep(Duration::from_millis(10));
            }
            OpenClipboard(owner) != 0
        }) {
            return Err("The clipboard is in use by another program.".into());
        }
        EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
        let to = if mem.is_null() { ptr::null_mut() } else { GlobalLock(mem) };
        let mut ok = false;
        if !to.is_null() {
            ptr::copy_nonoverlapping(wide.as_ptr(), to.cast(), wide.len());
            GlobalUnlock(mem);
            ok = !SetClipboardData(CF_UNICODETEXT, mem).is_null();
        }
        if !ok && !mem.is_null() {
            GlobalFree(mem);
        }
        CloseClipboard();
        if ok { Ok(()) } else { Err("Cannot write to the clipboard.".into()) }
    }
}
