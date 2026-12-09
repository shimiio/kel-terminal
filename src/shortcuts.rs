//! Kel's shortcuts as a table: which key, with which modifiers, does which
//! `Action`. Each system has its own (`Bindings::defaults`): Ctrl+Shift on
//! Windows and Linux, Cmd on a Mac, as their other apps have them.
//!
//! A key is its place on the keyboard (winit's `KeyCode`), not the letter the
//! layout gives it: Ctrl+Shift+T is the same key in Russian, where it types `Е`.
//! Its name is the US keyboard's: `T`, `,`, `/`, `PageUp`, `→`.
//!
//! `Chord::name` writes a shortcut as the palette and the help show it
//! ("Ctrl+Shift+T"), and `Chord::parse` reads it back.

use crate::keys::Action;
use winit::keyboard::{KeyCode, ModifiersState};

/// A key and the modifiers held with it: exactly these, no others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub key: KeyCode,
    pub ctrl: bool,
    pub shift: bool,
    /// Option on a Mac.
    pub alt: bool,
    /// Cmd on a Mac, the Windows key on Windows, Super on Linux.
    pub cmd: bool,
}

/// The keys by name, those that aren't a letter, a digit or F1…F12. The first
/// name of a key is how it's written; the others are read too.
const NAMED: &[(KeyCode, &[&str])] = &[
    (KeyCode::Tab, &["Tab"]),
    (KeyCode::Enter, &["Enter"]),
    (KeyCode::Space, &["Space"]),
    (KeyCode::Backspace, &["Backspace"]),
    (KeyCode::Escape, &["Esc", "Escape"]),
    (KeyCode::Insert, &["Insert", "Ins"]),
    (KeyCode::Delete, &["Del", "Delete"]),
    (KeyCode::Home, &["Home"]),
    (KeyCode::End, &["End"]),
    (KeyCode::PageUp, &["PageUp", "PgUp"]),
    (KeyCode::PageDown, &["PageDown", "PgDn"]),
    (KeyCode::ArrowLeft, &["←", "Left"]),
    (KeyCode::ArrowRight, &["→", "Right"]),
    (KeyCode::ArrowUp, &["↑", "Up"]),
    (KeyCode::ArrowDown, &["↓", "Down"]),
    (KeyCode::Backquote, &["`"]),
    (KeyCode::Minus, &["-"]),
    (KeyCode::Equal, &["="]),
    (KeyCode::BracketLeft, &["["]),
    (KeyCode::BracketRight, &["]"]),
    (KeyCode::Backslash, &["\\"]),
    (KeyCode::Semicolon, &[";"]),
    (KeyCode::Quote, &["'"]),
    (KeyCode::Comma, &[","]),
    (KeyCode::Period, &["."]),
    (KeyCode::Slash, &["/"]),
];

const LETTERS: [KeyCode; 26] = [
    KeyCode::KeyA,
    KeyCode::KeyB,
    KeyCode::KeyC,
    KeyCode::KeyD,
    KeyCode::KeyE,
    KeyCode::KeyF,
    KeyCode::KeyG,
    KeyCode::KeyH,
    KeyCode::KeyI,
    KeyCode::KeyJ,
    KeyCode::KeyK,
    KeyCode::KeyL,
    KeyCode::KeyM,
    KeyCode::KeyN,
    KeyCode::KeyO,
    KeyCode::KeyP,
    KeyCode::KeyQ,
    KeyCode::KeyR,
    KeyCode::KeyS,
    KeyCode::KeyT,
    KeyCode::KeyU,
    KeyCode::KeyV,
    KeyCode::KeyW,
    KeyCode::KeyX,
    KeyCode::KeyY,
    KeyCode::KeyZ,
];

const DIGITS: [KeyCode; 10] = [
    KeyCode::Digit0,
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

const F_KEYS: [KeyCode; 12] = [
    KeyCode::F1,
    KeyCode::F2,
    KeyCode::F3,
    KeyCode::F4,
    KeyCode::F5,
    KeyCode::F6,
    KeyCode::F7,
    KeyCode::F8,
    KeyCode::F9,
    KeyCode::F10,
    KeyCode::F11,
    KeyCode::F12,
];

impl Chord {
    /// The key `key` pressed with `mods` held.
    pub fn pressed(key: KeyCode, mods: ModifiersState) -> Chord {
        Chord {
            key,
            ctrl: mods.control_key(),
            shift: mods.shift_key(),
            alt: mods.alt_key(),
            cmd: mods.super_key(),
        }
    }

    /// As the palette and the help show it: "Ctrl+Shift+T", "Cmd+Option+→" on
    /// a Mac (`mac`). The modifiers in one order: Ctrl, Cmd, Alt, Shift.
    pub fn name(&self, mac: bool) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.cmd {
            parts.push(match (mac, cfg!(windows)) {
                (true, _) => "Cmd",
                (false, true) => "Win",
                (false, false) => "Super",
            });
        }
        if self.alt {
            parts.push(if mac { "Option" } else { "Alt" });
        }
        if self.shift {
            parts.push("Shift");
        }
        let key = key_name(self.key);
        parts.push(&key);
        parts.join("+")
    }

    /// A shortcut written as `name` writes it, any case: "ctrl+shift+t" too,
    /// and the other names of a key or a modifier ("Option" and "Alt", "Cmd",
    /// "Win" and "Super", "PgUp", "Left"). The error says what's wrong.
    pub fn parse(text: &str) -> Result<Chord, String> {
        // `+` only separates: Ctrl++ is Ctrl+=, the key `+` is on.
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let key = parts.pop().unwrap_or_default();
        let key = key_by_name(key).ok_or_else(|| format!("no key \"{key}\" in \"{text}\""))?;
        let mut chord = Chord {
            key,
            ctrl: false,
            shift: false,
            alt: false,
            cmd: false,
        };
        for part in parts {
            let held = match part.to_lowercase().as_str() {
                "ctrl" | "control" => &mut chord.ctrl,
                "shift" => &mut chord.shift,
                "alt" | "option" | "opt" => &mut chord.alt,
                "cmd" | "command" | "win" | "super" | "meta" => &mut chord.cmd,
                _ => return Err(format!("no modifier \"{part}\" in \"{text}\"")),
            };
            *held = true;
        }
        Ok(chord)
    }
}

/// The name of a key, as `Chord::name` writes it: `T`, `9`, `F5`, `PageUp`.
fn key_name(key: KeyCode) -> String {
    if let Some(i) = LETTERS.iter().position(|&k| k == key) {
        return char::from(b'A' + i as u8).to_string();
    }
    if let Some(i) = DIGITS.iter().position(|&k| k == key) {
        return i.to_string();
    }
    if let Some(i) = F_KEYS.iter().position(|&k| k == key) {
        return format!("F{}", i + 1);
    }
    NAMED
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, names)| names[0].to_string())
        .unwrap_or_else(|| format!("{key:?}"))
}

/// The key named `name`, any case.
fn key_by_name(name: &str) -> Option<KeyCode> {
    let upper = name.to_uppercase();
    let mut chars = upper.chars();
    if let (Some(c), None) = (chars.next(), chars.clone().next()) {
        if c.is_ascii_uppercase() {
            return Some(LETTERS[(c as u8 - b'A') as usize]);
        }
        if c.is_ascii_digit() {
            return Some(DIGITS[(c as u8 - b'0') as usize]);
        }
    }
    if let Some(n) = upper
        .strip_prefix('F')
        .and_then(|n| n.parse::<usize>().ok())
    {
        return F_KEYS.get(n.checked_sub(1)?).copied();
    }
    NAMED
        .iter()
        .find(|(_, names)| names.iter().any(|n| n.eq_ignore_ascii_case(name)))
        .map(|(key, _)| *key)
}

/// Kel's shortcuts: which chord does what. A chord does one thing; an action
/// can have several chords (Ctrl+= and Ctrl+Shift+=), the first is its name.
#[derive(Clone, Debug, PartialEq)]
pub struct Bindings(Vec<(Chord, Action)>);

impl Bindings {
    /// What `chord` does, if it's one of Kel's.
    pub fn action(&self, chord: Chord) -> Option<Action> {
        self.0
            .iter()
            .find(|(c, _)| *c == chord)
            .map(|(_, action)| action.clone())
    }

    /// The first chord of `action`, if it has one.
    pub fn chord(&self, action: &Action) -> Option<Chord> {
        self.0.iter().find(|(_, a)| a == action).map(|(c, _)| *c)
    }

    /// The shortcuts of each system (`mac` or not).
    pub fn defaults(mac: bool) -> Bindings {
        if mac { mac_defaults() } else { pc_defaults() }
    }
}

/// Builds a table from `(modifiers and key, action)`, written as `Chord::name`
/// reads them. Only Kel's own text: a typo is a bug, caught by the tests.
/// And tab 1…8 by its digit, with `tab_key` (Ctrl, Cmd).
fn table(tab_key: &str, rows: &[(&str, Action)]) -> Bindings {
    let chord = |text: &str| Chord::parse(text).unwrap_or_else(|e| panic!("{e}"));
    let mut list: Vec<_> = rows
        .iter()
        .map(|(text, a)| (chord(text), a.clone()))
        .collect();
    for n in 1..=8 {
        list.push((chord(&format!("{tab_key}+{n}")), Action::GoToTab(n)));
    }
    Bindings(list)
}

/// Windows' and Linux's. Every shortcut uses Ctrl, most with Shift: Ctrl and a
/// letter alone is the shell's (Ctrl+T, Ctrl+E, Ctrl+R, Ctrl+P: nvim's too).
/// Not with Alt: Ctrl+Alt is AltGr on many layouts, and AltGr types letters
/// (Polish AltGr+C is `ć`, not a Ctrl+C). Except the arrows: they type
/// nothing, with AltGr neither.
fn pc_defaults() -> Bindings {
    table(
        "Ctrl",
        &[
            ("Ctrl+Shift+T", Action::NewTab),
            ("Ctrl+Shift+W", Action::CloseTab),
            ("Ctrl+Tab", Action::NextTab),
            ("Ctrl+Shift+Tab", Action::PreviousTab),
            ("Ctrl+9", Action::LastTab),                // like browsers
            ("Ctrl+Shift+PageUp", Action::MoveTabLeft), // like browsers too
            ("Ctrl+Shift+PageDown", Action::MoveTabRight),
            ("Ctrl+Shift+E", Action::EditTab),
            ("Ctrl+Shift+V", Action::Paste),
            ("Ctrl+Shift+C", Action::Copy),
            ("Ctrl+C", Action::Interrupt),
            ("Ctrl+Shift+F", Action::Find),
            // Not Ctrl+Space: PowerShell's list of completions, nvim's too.
            ("Ctrl+Shift+A", Action::Ask),
            ("Ctrl+Shift+B", Action::Sidebar), // like VS Code's Ctrl+B
            ("Ctrl+Shift+H", Action::OpenHome),
            ("Ctrl+Alt+→", Action::NextProject),
            ("Ctrl+Alt+←", Action::PreviousProject),
            ("Ctrl+Shift+R", Action::RunTabCommand),
            // With or without Shift: Ctrl+Shift+= is Ctrl++.
            ("Ctrl+=", Action::ZoomIn),
            ("Ctrl+Shift+=", Action::ZoomIn),
            ("Ctrl+-", Action::ZoomOut),
            ("Ctrl+Shift+-", Action::ZoomOut),
            ("Ctrl+0", Action::ZoomReset),
            ("Ctrl+Shift+0", Action::ZoomReset),
            ("Ctrl+,", Action::Settings),
            ("Ctrl+Shift+,", Action::Settings),
            ("Ctrl+Shift+P", Action::Palette),
            // Ctrl+? : the question mark's key. Not F1, which programs have (htop,
            // mc, nvim: their own help); not Ctrl+/ alone, which nvim plugins use.
            ("Ctrl+Shift+/", Action::Help),
        ],
    )
}

/// A Mac's: with Cmd, as its other apps have them. Ctrl is the shell's there,
/// as in Terminal (Ctrl+C, Ctrl+R, Ctrl+T), so Cmd needs no Shift to stay out
/// of its way; but Ctrl+Tab, which Terminal has too. Cmd+Q, Cmd+H and Cmd+M are
/// Kel's own: the Mac's menu would quit without saving.
fn mac_defaults() -> Bindings {
    table(
        "Cmd",
        &[
            ("Cmd+T", Action::NewTab),
            ("Cmd+W", Action::CloseTab),
            // Cmd+} and Cmd+{, as Safari and Terminal; Ctrl+Tab too.
            ("Cmd+Shift+]", Action::NextTab),
            ("Ctrl+Tab", Action::NextTab),
            ("Cmd+Shift+[", Action::PreviousTab),
            ("Ctrl+Shift+Tab", Action::PreviousTab),
            ("Cmd+9", Action::LastTab),
            // A Mac's keyboard has no PageUp: the arrows, as iTerm.
            ("Cmd+Shift+←", Action::MoveTabLeft),
            ("Cmd+Shift+→", Action::MoveTabRight),
            ("Cmd+E", Action::EditTab),
            ("Cmd+V", Action::Paste),
            ("Cmd+C", Action::Copy),
            ("Ctrl+C", Action::Interrupt),
            ("Cmd+F", Action::Find),
            // With Shift: Cmd+A is "select all" in Mac apps.
            ("Cmd+Shift+A", Action::Ask),
            ("Cmd+B", Action::Sidebar),
            // Cmd+H alone hides, on every Mac.
            ("Cmd+Shift+H", Action::OpenHome),
            // Cmd+Option: the arrows only. Option types letters on a Mac.
            ("Cmd+Option+→", Action::NextProject),
            ("Cmd+Option+←", Action::PreviousProject),
            ("Cmd+R", Action::RunTabCommand),
            ("Cmd+=", Action::ZoomIn),
            ("Cmd+Shift+=", Action::ZoomIn),
            ("Cmd+-", Action::ZoomOut),
            ("Cmd+Shift+-", Action::ZoomOut),
            ("Cmd+0", Action::ZoomReset),
            ("Cmd+Shift+0", Action::ZoomReset),
            ("Cmd+,", Action::Settings),
            ("Cmd+Shift+P", Action::Palette),
            // Cmd+?, as the Help menu of Mac apps.
            ("Cmd+Shift+/", Action::Help),
            ("Cmd+Q", Action::Quit),
            ("Cmd+H", Action::Hide),
            ("Cmd+M", Action::Minimize),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chord_by_its_name_and_back() {
        let chord = Chord::parse("Ctrl+Shift+T").unwrap();
        assert_eq!(
            chord,
            Chord::pressed(
                KeyCode::KeyT,
                ModifiersState::CONTROL | ModifiersState::SHIFT
            )
        );
        assert_eq!(chord.name(false), "Ctrl+Shift+T");
        // Any case, other names, any order.
        assert_eq!(Chord::parse("shift + ctrl + t"), Ok(chord));
        let pgup = Chord::parse("Ctrl+Shift+PgUp").unwrap();
        assert_eq!(pgup.name(false), "Ctrl+Shift+PageUp");
        assert_eq!(
            Chord::parse("ctrl+alt+right").unwrap().name(false),
            "Ctrl+Alt+→"
        );
        assert_eq!(Chord::parse("Alt+Left").unwrap().name(true), "Option+←");
        assert_eq!(Chord::parse("ctrl+f5").unwrap().name(false), "Ctrl+F5");
        assert_eq!(Chord::parse("Ctrl+-").unwrap().key, KeyCode::Minus);
        // A key alone: F3, as some apps have it.
        assert_eq!(Chord::parse("F3").unwrap().name(false), "F3");
    }

    #[test]
    fn what_isnt_a_chord() {
        assert!(
            Chord::parse("Ctrl+Shift+Banana")
                .unwrap_err()
                .contains("\"Banana\"")
        );
        assert!(Chord::parse("Hyper+T").unwrap_err().contains("\"Hyper\""));
        assert!(Chord::parse("").is_err());
        assert!(Chord::parse("Ctrl+").is_err());
        assert!(Chord::parse("F13").is_err() && Chord::parse("F0").is_err());
    }

    #[test]
    fn every_key_has_a_name_read_back() {
        let keys = LETTERS
            .iter()
            .chain(&DIGITS)
            .chain(&F_KEYS)
            .chain(NAMED.iter().map(|(key, _)| key));
        for &key in keys {
            let chord = Chord::pressed(key, ModifiersState::CONTROL);
            assert_eq!(Chord::parse(&chord.name(false)), Ok(chord), "{key:?}");
        }
    }

    #[test]
    fn a_chord_does_one_thing() {
        for mac in [false, true] {
            let Bindings(list) = Bindings::defaults(mac);
            for (i, (chord, action)) in list.iter().enumerate() {
                let first = list.iter().position(|(c, _)| c == chord).unwrap();
                assert_eq!(first, i, "{} twice: {action:?}", chord.name(mac));
            }
        }
    }
}
