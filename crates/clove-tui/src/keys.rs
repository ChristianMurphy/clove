//! Key bindings: one table per view, read by its key handler, by its footer
//! hints and, for the main view, by the help screen.

use crate::model::Hit;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// A key a binding answers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// With or without modifiers.
    Any(KeyCode),
    /// Only with ctrl held; wins over an `Any` of the same key.
    Ctrl(KeyCode),
}

/// A row of the help screen.
#[derive(Debug, Clone, Copy)]
pub struct Help {
    pub section: &'static str,
    /// The keys as the help screen lists them, often several bindings' worth.
    pub keys: &'static str,
    pub text: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct Binding<A: 'static> {
    /// The first one is what a click on the hint replays.
    pub keys: &'static [Key],
    /// The key as the footer shows it.
    pub shown: &'static str,
    pub label: &'static str,
    /// The longer story of the footer hint, where the label is terse.
    pub tip: Option<&'static str>,
    pub help: Option<Help>,
    pub action: A,
}

pub const fn bind<A: Copy>(
    keys: &'static [Key],
    shown: &'static str,
    label: &'static str,
    action: A,
) -> Binding<A> {
    Binding {
        keys,
        shown,
        label,
        tip: None,
        help: None,
        action,
    }
}

impl<A: Copy> Binding<A> {
    pub const fn tip(mut self, tip: &'static str) -> Self {
        self.tip = Some(tip);
        self
    }

    pub const fn help(mut self, section: &'static str, keys: &'static str, text: &'static str) -> Self {
        self.help = Some(Help { section, keys, text });
        self
    }
}

/// The action bound to `k`: a ctrl binding first, then one for the bare key.
pub fn find<A: Copy>(table: &[Binding<A>], k: KeyEvent) -> Option<A> {
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    let has = |key: Key| table.iter().find(|b| b.keys.contains(&key)).map(|b| b.action);
    ctrl.then(|| has(Key::Ctrl(k.code)))
        .flatten()
        .or_else(|| has(Key::Any(k.code)))
}

/// A footer hint: a key, what it does, and the key a click on it replays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hint {
    pub key: &'static str,
    pub label: &'static str,
    pub code: KeyCode,
    pub mods: KeyModifiers,
    pub tip: Option<&'static str>,
}

impl Hint {
    /// Another label for the same key; the tip went with the old one.
    pub fn label(mut self, label: &'static str) -> Self {
        self.label = label;
        self.tip = None;
        self
    }

    pub fn tip(mut self, tip: &'static str) -> Self {
        self.tip = Some(tip);
        self
    }
}

/// The hint for `action`, from the first binding to it. One for an action
/// with no binding replays nothing (the hints test catches it).
pub fn hint<A: Copy + PartialEq>(table: &[Binding<A>], action: A) -> Hint {
    let b = table.iter().find(|b| b.action == action);
    let (code, mods) = match b.and_then(|b| b.keys.first()) {
        Some(Key::Ctrl(c)) => (*c, KeyModifiers::CONTROL),
        Some(Key::Any(c)) if *c == KeyCode::BackTab => (*c, KeyModifiers::SHIFT),
        Some(Key::Any(c)) => (*c, KeyModifiers::NONE),
        None => (KeyCode::Null, KeyModifiers::NONE),
    };
    Hint {
        key: b.map_or("?", |b| b.shown),
        label: b.map_or("unbound", |b| b.label),
        code,
        mods,
        tip: b.and_then(|b| b.tip),
    }
}

/// What a click on a button bound to `action` does: replay its key.
pub fn hit<A: Copy + PartialEq>(table: &[Binding<A>], action: A) -> Hit {
    let h = hint(table, action);
    Hit::Key(h.code, h.mods)
}

/// The help screen's sections, in the table's order, with their rows.
pub fn help<A>(table: &[Binding<A>]) -> Vec<(&'static str, Vec<Help>)> {
    let mut out: Vec<(&'static str, Vec<Help>)> = vec![];
    for h in table.iter().filter_map(|b| b.help) {
        match out.iter_mut().find(|(s, _)| *s == h.section) {
            Some((_, rows)) => rows.push(h),
            None => out.push((h.section, vec![h])),
        }
    }
    out
}

/// What a key does in a yes-or-no question with two buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// The focused button.
    Press,
    /// Focus the other button.
    Swap,
    No,
    Yes,
    /// Yes, harder (where the question has such a thing).
    Force,
}

pub const ASK: &[Binding<Ask>] = &[
    bind(
        &[Key::Any(KeyCode::Enter), Key::Any(KeyCode::Char(' '))],
        "⏎",
        "ok",
        Ask::Press,
    ),
    bind(
        &[
            Key::Any(KeyCode::Right),
            Key::Any(KeyCode::Left),
            Key::Any(KeyCode::Tab),
            Key::Any(KeyCode::BackTab),
            Key::Any(KeyCode::Up),
            Key::Any(KeyCode::Down),
        ],
        "←→",
        "move",
        Ask::Swap,
    ),
    bind(
        &[
            Key::Any(KeyCode::Esc),
            Key::Any(KeyCode::Char('n')),
            Key::Any(KeyCode::Char('q')),
        ],
        "esc",
        "cancel",
        Ask::No,
    ),
    bind(&[Key::Any(KeyCode::Char('y'))], "y", "yes", Ask::Yes),
];

#[cfg(test)]
mod tests {
    use super::*;
    use Key::*;

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum A {
        Reload,
        Refresh,
        Down,
    }

    const T: &[Binding<A>] = &[
        bind(&[Any(KeyCode::Char('r'))], "r", "refresh", A::Refresh),
        bind(&[Ctrl(KeyCode::Char('r'))], "ctrl-r", "reload", A::Reload),
        bind(
            &[Any(KeyCode::Down), Any(KeyCode::Char('j'))],
            "↑↓",
            "move",
            A::Down,
        ),
    ];

    #[test]
    fn ctrl_bindings_win_over_bare_keys() {
        let k = |c, m| KeyEvent::new(KeyCode::Char(c), m);
        assert_eq!(find(T, k('r', KeyModifiers::NONE)), Some(A::Refresh));
        assert_eq!(find(T, k('r', KeyModifiers::CONTROL)), Some(A::Reload));
        assert_eq!(find(T, k('j', KeyModifiers::CONTROL)), Some(A::Down));
        assert_eq!(find(T, k('x', KeyModifiers::NONE)), None);
    }

    #[test]
    fn hints_replay_the_first_key() {
        let h = hint(T, A::Down);
        assert_eq!((h.key, h.label, h.code), ("↑↓", "move", KeyCode::Down));
        assert_eq!(hint(T, A::Reload).mods, KeyModifiers::CONTROL);
    }
}
