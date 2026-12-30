//! 全域快捷鍵的寫法（「Ctrl+Alt+T」）與可以設哪些。

/// 一組快捷鍵；`key` 是 Windows 的虛擬鍵碼。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: u32,
}

/// (名稱, 虛擬鍵碼)；字母、數字、F1～F24 另外算。
const NAMED: [(&str, u32); 11] = [
    ("Space", 0x20),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("End", 0x23),
    ("Home", 0x24),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
];
const F1: u32 = 0x70;

fn key_code(name: &str) -> Option<u32> {
    let mut chars = name.chars();
    let first = chars.next()?;
    if chars.next().is_none() {
        return first
            .is_ascii_alphanumeric()
            .then(|| u32::from(first.to_ascii_uppercase()));
    }
    if let Some(number) = name
        .strip_prefix(['f', 'F'])
        .and_then(|n| n.parse::<u32>().ok())
    {
        return (1..=24).contains(&number).then(|| F1 + number - 1);
    }
    NAMED
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, code)| *code)
}

fn key_name(code: u32) -> String {
    if (F1..F1 + 24).contains(&code) {
        return format!("F{}", code - F1 + 1);
    }
    match NAMED.iter().find(|(_, c)| *c == code) {
        Some((name, _)) => (*name).to_owned(),
        None => char::from_u32(code).unwrap_or('?').to_string(),
    }
}

impl Hotkey {
    /// 按下的組合能不能當快捷鍵；不行的話說原因。
    pub fn new(
        key: &str,
        ctrl: bool,
        alt: bool,
        shift: bool,
        win: bool,
    ) -> Result<Self, &'static str> {
        if ctrl && shift && key.eq_ignore_ascii_case("escape") {
            return Err(crate::t!(core::hotkey::builtin));
        }
        let Some(code) = key_code(key) else {
            return Err(crate::t!(core::hotkey::bad_key));
        };
        if !(ctrl || alt || win) {
            return Err(crate::t!(core::hotkey::need_modifier));
        }
        if ctrl && alt && code == 0x2E {
            return Err(crate::t!(core::hotkey::reserved));
        }
        Ok(Self {
            ctrl,
            alt,
            shift,
            win,
            key: code,
        })
    }

    /// 讀設定檔裡存的字。
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let key = parts.pop()?;
        let mut held = [false; 4];
        for part in parts {
            let at = ["ctrl", "alt", "shift", "win"]
                .iter()
                .position(|m| m.eq_ignore_ascii_case(part))?;
            held[at] = true;
        }
        let [ctrl, alt, shift, win] = held;
        Self::new(key, ctrl, alt, shift, win).ok()
    }
}

impl std::fmt::Display for Hotkey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (held, name) in [
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
            (self.win, "Win+"),
        ] {
            if held {
                f.write_str(name)?;
            }
        }
        f.write_str(&key_name(self.key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trips() {
        for text in ["Ctrl+Alt+T", "Ctrl+Shift+Alt+F12", "Win+PageUp", "Alt+7"] {
            let parsed = Hotkey::parse(text).unwrap();
            assert_eq!(Hotkey::parse(&parsed.to_string()), Some(parsed), "{text}");
        }
        assert_eq!(
            Hotkey::parse("ctrl+alt+f22").unwrap().to_string(),
            "Ctrl+Alt+F22"
        );
        assert_eq!(Hotkey::parse("Ctrl+Alt+T").unwrap().key, u32::from(b'T'));
        assert_eq!(Hotkey::parse("亂寫"), None);
    }

    #[test]
    fn refuses_the_built_in_shortcut_and_bare_keys() {
        assert!(Hotkey::new("escape", true, false, true, false).is_err());
        assert!(Hotkey::new("t", false, false, false, false).is_err());
        assert!(Hotkey::new("t", false, false, true, false).is_err());
        assert!(Hotkey::new("delete", true, true, false, false).is_err());
        assert!(Hotkey::new("tab", true, false, false, false).is_err());
        assert!(Hotkey::new("t", true, true, false, false).is_ok());
    }
}
