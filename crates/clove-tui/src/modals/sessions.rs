//! The agent sessions linked to a clone, to join one.

use crate::app::{App, Effect};
use crate::fmt::{self, pad, trunc, width};
use crate::keys::{Binding, Hint, Key::Any, Key::Ctrl, bind, find, hint};
use crate::model::*;
use crate::theme::*;
use crate::ui::*;
use crate::worker::guarded;
use clove_core::Clove;
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode::*;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

/// The agent sessions linked to a clone, to join one.
#[derive(Debug, Clone)]
pub struct SessionsView {
    pub name: String,
    pub cursor: usize,
}

impl App {
    /// `J`: the agent sessions linked to the selected clone, to join one.
    pub(crate) fn open_sessions(&mut self) {
        let Some(c) = self.selected_clone().cloned() else {
            return;
        };
        self.modal = Some(Modal::Sessions(SessionsView {
            name: c.name,
            cursor: 0,
        }));
        self.poll.sessions_ms = None;
    }

    pub(crate) fn sessions_key(&mut self, mut v: SessionsView, k: KeyEvent) -> (Option<Modal>, Vec<Effect>) {
        let list = self.sessions_of(&v.name).cloned().unwrap_or_default();
        let n = list.len();
        match find(KEYS, k) {
            Some(SessionsKey::Close) => return (None, vec![]),
            Some(SessionsKey::Move(d)) => {
                v.cursor = v.cursor.saturating_add_signed(d).min(n.saturating_sub(1))
            }
            Some(SessionsKey::Top) => v.cursor = 0,
            Some(SessionsKey::Bottom) => v.cursor = n.saturating_sub(1),
            Some(SessionsKey::Relink) => self.poll.sessions_ms = None,
            Some(SessionsKey::Join) => {
                if let Some(l) = list.get(v.cursor) {
                    let s = &l.session;
                    if !s.can_resume {
                        self.toast(
                            ToastKind::Info,
                            format!("{} sessions can't be joined from clove", s.source_label),
                        );
                    } else if let Some(lv) = &s.live {
                        self.toast(
                            ToastKind::Info,
                            format!("it still runs (pid {}): switch to its terminal", lv.pid),
                        );
                    } else {
                        let id = s.id.clone();
                        return (Some(Modal::Sessions(v)), vec![Effect::Resume { id }]);
                    }
                }
            }
            None => {}
        }
        (Some(Modal::Sessions(v)), vec![])
    }

    pub(crate) fn on_sessions(&mut self, root: PathBuf, result: Result<clove_core::sessions::Links, String>) {
        self.poll.sessions_loading = false;
        if self.repo().is_some_and(|r| r.root == root) {
            self.poll.sessions_ms = Some(self.now_ms);
        }
        match result {
            Ok(l) => {
                self.sessions.insert(root, l);
            }
            Err(e) => self.toast(ToastKind::Err, format!("agent sessions: {e}")),
        }
        if let Some(Modal::Sessions(v)) = &mut self.modal {
            let n = self
                .repos
                .get(self.repo_idx)
                .and_then(|r| self.sessions.get(&r.root))
                .and_then(|l| l.get(&v.name))
                .map_or(0, Vec::len);
            v.cursor = v.cursor.min(n.saturating_sub(1));
        }
    }
}

// ---- background work ---------------------------------------------------

/// Refreshes the agent-session index and links the repo's clones. A cold
/// index (the first run) reads the last 30 days of logs: a second or so.
pub fn load_sessions(tx: Sender<Msg>, root: PathBuf) {
    std::thread::spawn(move || {
        let result = guarded(|| {
            let c = Clove::open(&root).map_err(|e| format!("{e:#}"))?;
            c.sessions().map(|(l, _)| l).map_err(|e| format!("{e:#}"))
        });
        let _ = tx.send(Msg::Sessions { root, result });
    });
}

// ---- drawing -----------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionsKey {
    Close,
    Move(isize),
    Top,
    Bottom,
    Relink,
    Join,
}

pub const KEYS: &[Binding<SessionsKey>] = &[
    bind(&[Any(Down), Any(Char('j'))], "↑↓", "pick", SessionsKey::Move(1)),
    bind(&[Any(Up), Any(Char('k'))], "↑", "pick", SessionsKey::Move(-1)),
    bind(&[Any(Home)], "home", "first", SessionsKey::Top),
    bind(&[Any(End)], "end", "last", SessionsKey::Bottom),
    bind(&[Ctrl(Char('r'))], "ctrl-r", "relink", SessionsKey::Relink),
    bind(&[Any(Enter), Any(Char('r'))], "⏎", "join", SessionsKey::Join),
    bind(
        &[Any(Esc), Any(Char('q')), Any(Char('J'))],
        "esc",
        "close",
        SessionsKey::Close,
    ),
];

pub fn hints() -> Vec<Hint> {
    [SessionsKey::Move(1), SessionsKey::Join, SessionsKey::Close]
        .map(|a| hint(KEYS, a))
        .to_vec()
}

pub fn draw(f: &mut Frame, app: &App, out: &mut Drawn, area: Rect, v: &SessionsView) {
    use clove_core::sessions::Strength;
    let w: u16 = 96.min(area.width.saturating_sub(4)).max(44);
    let iw = (w - 6) as usize;
    let list = app.sessions_of(&v.name);
    let mut lines = vec![];
    let mut keys: Vec<(u16, u16, u16, KeyCode)> = vec![];
    match &list {
        None => lines.push(Line::from(Span::styled(
            format!("{} reading agent logs", spinner(app.now_ms)),
            muted(),
        ))),
        Some(l) if l.is_empty() => lines.push(Line::from(Span::styled(
            "no agent session linked: none ran in it, on its branch, or made it",
            muted(),
        ))),
        Some(l) => {
            let cursor = v.cursor.min(l.len() - 1);
            let sw = l
                .iter()
                .map(|x| width(&agent_name(&x.session)) + 2)
                .max()
                .unwrap_or(8)
                .min(18);
            let (kw, aw) = (7, 7);
            let tw = iw.saturating_sub(2 + sw + 2 + kw + 2 + aw).max(10);
            for (i, x) in l.iter().enumerate() {
                let s = &x.session;
                let on = i == cursor;
                let glyph = clove_core::sessions::source(&s.source).map_or("·", |x| x.glyph());
                let strength = match x.strength {
                    Strength::Made | Strength::Strong => fg(SAGE),
                    Strength::Medium => fg(PLUM),
                    Strength::Weak => muted(),
                };
                let age = match &s.live {
                    Some(lv) => Span::styled(
                        format!("{:>aw$}", format!("● {}", lv.status.as_deref().unwrap_or("live"))),
                        fg(SAGE),
                    ),
                    None => Span::styled(
                        format!("{:>aw$}", fmt::age(app.now_unix.saturating_sub(s.last_at))),
                        muted(),
                    ),
                };
                lines.push(Line::from(vec![
                    if on {
                        Span::styled("› ", fg(BOTTLE).add_modifier(Modifier::BOLD))
                    } else {
                        Span::raw("  ")
                    },
                    Span::styled(
                        pad(&trunc(&format!("{glyph} {}", agent_name(s)), sw), sw),
                        muted(),
                    ),
                    Span::raw("  "),
                    Span::styled(
                        pad(&trunc(&s.title, tw), tw),
                        if on { bold() } else { Style::new() },
                    ),
                    Span::raw("  "),
                    Span::styled(pad(x.strength.label(), kw), strength),
                    age,
                ]));
            }
            // The picked one: why it's linked, its parent, where it resumes.
            let x = &l[cursor];
            let s = &x.session;
            lines.push(Line::from(""));
            let mut about = format!("{} · {}", s.source_label, x.why);
            if let Some(p) = &s.parent_title {
                about.push_str(&format!(" · subagent of {p}"));
            }
            for t in fmt::wrap(&about, iw).into_iter().take(2) {
                lines.push(Line::from(Span::styled(t, muted())));
            }
            if let Some(cwd) = &s.cwd {
                lines.push(Line::from(Span::styled(
                    trunc(&format!("{} · {}", fmt::tilde(cwd), s.id), iw),
                    muted(),
                )));
            }
            if s.live.is_some() {
                lines.push(Line::from(Span::styled(
                    "it still runs: switch to its terminal rather than a second copy",
                    fg(AMBER),
                )));
            }
            // Its keys, here where they act, each one clickable.
            lines.push(Line::from(""));
            let mut spans = vec![];
            let mut xo = 0u16;
            let join = if s.can_resume {
                " join it here"
            } else {
                " (can't be joined)"
            };
            let close = hint(KEYS, SessionsKey::Close);
            for (h, label) in [
                (hint(KEYS, SessionsKey::Join), join.to_string()),
                (close, format!(" {}", close.label)),
            ] {
                let kw = (width(h.key) + width(&label)) as u16;
                keys.push((lines.len() as u16, xo, kw, h.code));
                spans.extend([
                    Span::styled(h.key, key()),
                    Span::styled(label, muted()),
                    Span::raw("   "),
                ]);
                xo += kw + 3;
            }
            lines.push(Line::from(spans));
        }
    }
    let h = (lines.len() as u16 + 4).min(area.height);
    let rect = centered(area, w, h);
    open_modal(f, &mut out.hits, area, rect);
    let block = modal_block(vec![
        Span::styled("agent sessions in ", title()),
        Span::styled(trunc(&v.name, iw.saturating_sub(18)), bold()),
    ]);
    let inner = block.inner(rect);
    f.render_widget(Paragraph::new(lines).block(block), rect);
    for (line, x, kw, code) in keys {
        let r = Rect::new(inner.x + x, inner.y + line, kw, 1).intersection(inner);
        if !r.is_empty() {
            out.hits.push((r, Hit::Key(code, KeyModifiers::NONE)));
        }
    }
}

/// "claude", "subagent", "codex": who a session belongs to.
fn agent_name(s: &clove_core::sessions::Session) -> String {
    match &s.kind {
        Some(_) => "subagent".into(),
        None => s.source.clone(),
    }
}
