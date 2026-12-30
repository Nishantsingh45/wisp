//! Parses hotkeys such as "Ctrl+Backquote" or "Ctrl+Alt+Space".

use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

/// (modifiers for RegisterHotKey, virtual key)
pub fn parse(s: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = MOD_NOREPEAT;
    let mut parts: Vec<String> = s.split('+').map(|p| p.trim().to_ascii_lowercase()).collect();
    let key = parts.pop()?;
    for m in parts {
        mods |= match m.as_str() {
            "ctrl" | "control" => MOD_CONTROL,
            "alt" => MOD_ALT,
            "shift" => MOD_SHIFT,
            "win" | "super" | "meta" => MOD_WIN,
            _ => return None,
        };
    }
    let key = key.strip_prefix("key").filter(|k| k.len() == 1).or_else(|| key.strip_prefix("digit")).unwrap_or(&key);
    let vk = match key {
        "backquote" | "`" => VK_OEM_3,
        "space" => VK_SPACE,
        "tab" => VK_TAB,
        "enter" => VK_RETURN,
        "insert" => VK_INSERT,
        "delete" => VK_DELETE,
        "home" => VK_HOME,
        "end" => VK_END,
        "pause" => VK_PAUSE,
        "capslock" => VK_CAPITAL,
        "scrolllock" => VK_SCROLL,
        "minus" | "-" => VK_OEM_MINUS,
        "equal" | "=" => VK_OEM_PLUS,
        "comma" | "," => VK_OEM_COMMA,
        "period" | "." => VK_OEM_PERIOD,
        "slash" | "/" => VK_OEM_2,
        "semicolon" | ";" => VK_OEM_1,
        "quote" | "'" => VK_OEM_7,
        "backslash" | "\\" => VK_OEM_5,
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => u16::from(k.as_bytes()[0].to_ascii_uppercase()),
        k => {
            let n: u16 = k.strip_prefix('f')?.parse().ok().filter(|n| (1..=24).contains(n))?;
            VK_F1 + n - 1
        }
    };
    Some((mods, u32::from(vk)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys() {
        assert_eq!(parse("Ctrl+Backquote"), Some((MOD_NOREPEAT | MOD_CONTROL, 0xC0)));
        assert_eq!(parse("ctrl + alt + Space"), Some((MOD_NOREPEAT | MOD_CONTROL | MOD_ALT, 0x20)));
        assert_eq!(parse("Shift+KeyD"), Some((MOD_NOREPEAT | MOD_SHIFT, 0x44)));
        assert_eq!(parse("F9"), Some((MOD_NOREPEAT, 0x78)));
        assert_eq!(parse("Ctrl+F"), Some((MOD_NOREPEAT | MOD_CONTROL, 0x46)));
        for bad in ["", "Ctrl+", "Foo+A", "Ctrl+F25", "Ctrl+é"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
