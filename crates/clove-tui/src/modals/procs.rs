//! The processes using a clone, to stop them.

use crate::app::{App, Effect};
use crate::fmt::{self, pad, trunc, width};
use crate::jobs::Finish;
use crate::keys::{Ask, Binding, Hint, Key::Any, Key::Ctrl, bind, find, hint};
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

/// The processes using a clone, to stop them.
#[derive(Debug, Clone)]
pub struct ProcsView {
    pub name: String,
    pub cursor: usize,
    /// Asking before stopping: these pids (None: all it may stop).
    pub confirm: Option<Option<Vec<i32>>>,
    /// Cancel has focus in the question (else stop).
    pub focus_cancel: bool,
}

impl App {
    /// `p`: the processes using the selected clone, to stop them.
    pub(crate) fn open_procs(&mut self) -> Vec<Effect> {
        let Some(c) = self.selected_clone().cloned() else {
            return vec![];
        };
        if !c.mounted {
            self.toast(
                ToastKind::Info,
                format!("{} is unmounted: nothing runs in it", c.name),
            );
            return vec![];
        }
        self.modal = Some(Modal::Procs(ProcsView {
            name: c.name,
            cursor: 0,
            confirm: None,
            focus_cancel: false,
        }));
        // Fresh as it opens.
        self.poll.procs_ms = None;
        vec![]
    }

    pub(crate) fn procs_key(&mut self, mut v: ProcsView, k: KeyEvent) -> (Option<Modal>, Vec<Effect>) {
        let list: Vec<clove_core::CloneProcess> = self.procs_of(&v.name).cloned().unwrap_or_default();
        if let Some(pids) = v.confirm.clone() {
            let go = |app: &mut Self, v: ProcsView, kill: bool| {
                let task = Task::StopProcs {
                    name: v.name.clone(),
                    pids: pids.clone(),
                    kill,
                };
                let fx = app.spawn(task, After::Nothing);
                let back = ProcsView {
                    confirm: None,
                    focus_cancel: false,
                    ..v
                };
                (Some(Modal::Procs(back)), fx)
            };
            return match find(CONFIRM, k) {
                Some(Ask::No) => {
                    v.confirm = None;
                    (Some(Modal::Procs(v)), vec![])
                }
                Some(Ask::Swap) => {
                    v.focus_cancel = !v.focus_cancel;
                    (Some(Modal::Procs(v)), vec![])
                }
                Some(Ask::Press) if v.focus_cancel => {
                    v.confirm = None;
                    v.focus_cancel = false;
                    (Some(Modal::Procs(v)), vec![])
                }
                Some(Ask::Press | Ask::Yes) => go(self, v, false),
                Some(Ask::Force) => go(self, v, true),
                None => (Some(Modal::Procs(v)), vec![]),
            };
        }
        let n = list.len();
        match find(KEYS, k) {
            Some(ProcsKey::Close) => return (None, vec![]),
            Some(ProcsKey::Move(d)) => v.cursor = v.cursor.saturating_add_signed(d).min(n.saturating_sub(1)),
            Some(ProcsKey::Top) => v.cursor = 0,
            Some(ProcsKey::Bottom) => v.cursor = n.saturating_sub(1),
            Some(ProcsKey::Rescan) => self.poll.procs_ms = None,
            Some(ProcsKey::Stop) => {
                if let Some(p) = list.get(v.cursor) {
                    match &p.keep {
                        Some(why) => {
                            self.toast(ToastKind::Info, format!("clove won't stop {}: {why}", p.label))
                        }
                        None => v.confirm = Some(Some(vec![p.pid])),
                    }
                }
            }
            Some(ProcsKey::StopAll) if list.iter().any(|p| p.keep.is_none()) => v.confirm = Some(None),
            Some(ProcsKey::StopAll) | None => {}
        }
        (Some(Modal::Procs(v)), vec![])
    }

    pub(crate) fn on_procs(&mut self, root: PathBuf, result: Result<Procs, String>) {
        self.poll.procs_loading = false;
        if self.repo().is_some_and(|r| r.root == root) {
            self.poll.procs_ms = Some(self.now_ms);
        }
        match result {
            Ok(p) => {
                self.procs.insert(root, p);
            }
            // Not worth a toast every few seconds; the next scan retries.
            Err(_) => {
                self.procs.remove(&root);
            }
        }
        if let Some(Modal::Procs(v)) = &mut self.modal {
            let n = self
                .procs
                .get(
                    &self
                        .repos
                        .get(self.repo_idx)
                        .map(|r| r.root.clone())
                        .unwrap_or_default(),
                )
                .and_then(|p| p.get(&v.name))
                .map_or(0, Vec::len);
            v.cursor = v.cursor.min(n.saturating_sub(1));
        }
    }

    pub(crate) fn stopped(&mut self, st: clove_core::Stopped, fin: &mut Finish) -> String {
        let n = st.stopped.len();
        let mut s = format!("stopped {n} process{}", if n == 1 { "" } else { "es" });
        if !st.removed.is_empty() {
            s.push_str(&format!("; removed {}", st.removed.join(", ")));
        }
        fin.toast(if n > 0 { ToastKind::Ok } else { ToastKind::Info }, s.clone());
        if !st.running.is_empty() {
            let pids: Vec<String> = st.running.iter().map(|p| format!("pid {p}")).collect();
            fin.toast(
                ToastKind::Warn,
                format!("{} still running: x on it, then k forces", pids.join(", ")),
            );
        }
        for r in &st.refused {
            fin.toast(ToastKind::Info, format!("kept pid {}: {}", r.pid, r.reason));
        }
        self.poll.procs_ms = None;
        s
    }
}

// ---- background work ---------------------------------------------------

/// The processes using each mounted clone of the repo: one scan for all.
pub fn load_procs(tx: Sender<Msg>, root: PathBuf) {
    std::thread::spawn(move || {
        let result = guarded(|| {
            let c = Clove::open(&root).map_err(|e| format!("{e:#}"))?;
            c.processes(&[]).map_err(|e| format!("{e:#}"))
        });
        let _ = tx.send(Msg::Procs { root, result });
    });
}

// ---- drawing -----------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcsKey {
    Close,
    Move(isize),
    Top,
    Bottom,
    Rescan,
    /// Asks before stopping the picked process.
    Stop,
    StopAll,
}

pub const KEYS: &[Binding<ProcsKey>] = &[
    bind(&[Any(Down), Any(Char('j'))], "↑↓", "pick", ProcsKey::Move(1)),
    bind(&[Any(Up), Any(Char('k'))], "↑", "pick", ProcsKey::Move(-1)),
    bind(&[Any(Home)], "home", "first", ProcsKey::Top),
    bind(&[Any(End)], "end", "last", ProcsKey::Bottom),
    bind(&[Ctrl(Char('r'))], "ctrl-r", "rescan", ProcsKey::Rescan),
    bind(
        &[Any(Char('x')), Any(Enter), Any(Delete)],
        "x",
        "stop it",
        ProcsKey::Stop,
    ),
    bind(
        &[Any(Char('X')), Any(Char('a'))],
        "X",
        "stop all",
        ProcsKey::StopAll,
    ),
    bind(
        &[Any(Esc), Any(Char('q')), Any(Char('p'))],
        "esc",
        "close",
        ProcsKey::Close,
    ),
];

/// The question before stopping: as [`ASK`], and `k` also kills what stays.
pub const CONFIRM: &[Binding<Ask>] = &[
    bind(&[Any(Enter), Any(Char(' '))], "⏎", "stop", Ask::Press),
    bind(&[Any(Char('k'))], "k", "force", Ask::Force),
    bind(
        &[Any(Right), Any(Left), Any(Tab), Any(BackTab), Any(Up), Any(Down)],
        "←→",
        "move",
        Ask::Swap,
    ),
    bind(
        &[Any(Esc), Any(Char('n')), Any(Char('q'))],
        "esc",
        "back",
        Ask::No,
    ),
    bind(&[Any(Char('y'))], "y", "stop", Ask::Yes),
];

pub fn hints(v: &ProcsView) -> Vec<Hint> {
    if v.confirm.is_some() {
        let press = hint(CONFIRM, Ask::Press);
        return vec![
            if v.focus_cancel {
                press.label("cancel")
            } else {
                press
            },
            hint(CONFIRM, Ask::Force),
            hint(CONFIRM, Ask::Swap),
            hint(CONFIRM, Ask::No),
        ];
    }
    [
        ProcsKey::Move(1),
        ProcsKey::Stop,
        ProcsKey::StopAll,
        ProcsKey::Close,
    ]
    .map(|a| hint(KEYS, a))
    .to_vec()
}

pub fn draw(f: &mut Frame, app: &App, out: &mut Drawn, area: Rect, v: &ProcsView) {
    let w: u16 = 80.min(area.width.saturating_sub(4)).max(40);
    let iw = (w - 6) as usize;
    let removing = app
        .current()
        .and_then(|d| d.clones.iter().find(|c| c.name == v.name))
        .is_some_and(|c| c.removing_when_free);
    let list = app.procs_of(&v.name);
    let mut lines = vec![];
    let mut buttons = None;
    let mut keys: Vec<(u16, u16, u16, KeyCode)> = vec![];
    if removing {
        lines.push(Line::from(Span::styled(
            "removing when free: it goes once these exit",
            fg(AMBER),
        )));
        lines.push(Line::from(""));
    }
    match &list {
        None => lines.push(Line::from(Span::styled(
            format!("{} scanning", spinner(app.now_ms)),
            muted(),
        ))),
        Some(l) if l.is_empty() => lines.push(Line::from(Span::styled("nothing uses it", muted()))),
        Some(l) => {
            let cursor = v.cursor.min(l.len() - 1);
            let pw = l.iter().map(|p| p.pid.to_string().len()).max().unwrap_or(5);
            let lw = l.iter().map(|p| width(&p.label)).max().unwrap_or(4).min(18);
            let ports = |p: &clove_core::CloneProcess| {
                p.ports
                    .iter()
                    .map(|n| format!(":{n}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let ow = l.iter().map(|p| width(&ports(p))).max().unwrap_or(0);
            let aw = 4;
            let rw = iw.saturating_sub(2 + pw + 2 + lw + 2 + ow + 2 + aw + 2).max(6);
            for (i, p) in l.iter().enumerate() {
                let on = i == cursor;
                let mut spans = vec![
                    if on {
                        Span::styled("› ", fg(BOTTLE).add_modifier(Modifier::BOLD))
                    } else {
                        Span::raw("  ")
                    },
                    Span::styled(format!("{:>pw$}", p.pid), muted()),
                    Span::raw("  "),
                    Span::styled(
                        pad(&trunc(&p.label, lw), lw),
                        if p.keep.is_some() || p.helper {
                            muted()
                        } else if on {
                            bold()
                        } else {
                            Style::new()
                        },
                    ),
                    Span::raw("  "),
                    Span::styled(pad(&trunc(&runs_in(p), rw), rw), fg(PLUM)),
                    Span::raw("  "),
                    Span::styled(pad(&ports(p), ow), fg(SAGE)),
                    Span::raw("  "),
                ];
                let age = p.age_secs.map(fmt::age).unwrap_or_default();
                spans.push(Span::styled(format!("{age:>aw$}"), muted()));
                lines.push(Line::from(spans));
            }
            lines.push(Line::from(""));
            let p = &l[cursor];
            for (i, line) in fmt::wrap(&p.args, iw).into_iter().take(2).enumerate() {
                let text = if i == 1 { trunc(&line, iw) } else { line };
                lines.push(Line::from(Span::styled(text, muted())));
            }
            if let Some(why) = &p.keep {
                lines.push(Line::from(Span::styled(
                    format!("clove won't stop it: {why}"),
                    muted(),
                )));
            } else if p.helper {
                lines.push(Line::from(Span::styled(
                    "a helper: clove stops it itself before unmount, remove or rename",
                    muted(),
                )));
            }
            if let Some(pids) = &v.confirm {
                lines.push(Line::from(""));
                let head = match pids.as_deref() {
                    Some([pid]) => {
                        let q = l.iter().find(|p| p.pid == *pid);
                        let what =
                            q.map_or_else(|| format!("pid {pid}"), |q| format!("{} (pid {pid})", q.label));
                        match q.and_then(|q| q.app.as_deref()) {
                            Some(a) => format!("! stop {what} in {a}?"),
                            None => format!("! stop {what}?"),
                        }
                    }
                    _ => {
                        let n = l.iter().filter(|p| p.keep.is_none()).count();
                        format!(
                            "! stop the {n} process{} using {}?",
                            if n == 1 { "" } else { "es" },
                            v.name
                        )
                    }
                };
                for t in fmt::wrap(&head, iw) {
                    lines.push(Line::from(Span::styled(
                        t,
                        fg(AMBER).add_modifier(Modifier::BOLD),
                    )));
                }
                for t in fmt::wrap(
                    "shells get SIGHUP, as when their window closes; the rest SIGTERM. k also sends SIGKILL to what still runs after 3s",
                    iw,
                ) {
                    lines.push(Line::from(Span::styled(t, muted())));
                }
                lines.push(Line::from(""));
                let b1 = button("stop", !v.focus_cancel, true);
                let b2 = button("cancel", v.focus_cancel, false);
                let (b1w, b2w) = (width(&b1.content) as u16, width(&b2.content) as u16);
                let bw = (b1w + 2 + b2w) as usize;
                buttons = Some((lines.len() as u16, b1w, b2w, bw));
                lines.push(Line::from(vec![
                    Span::raw(" ".repeat(iw.saturating_sub(bw))),
                    b1,
                    Span::raw("  "),
                    b2,
                ]));
            } else {
                // Its keys, here where they act, each one clickable.
                lines.push(Line::from(""));
                let mut spans = vec![];
                let mut x = 0u16;
                for h in [ProcsKey::Stop, ProcsKey::StopAll, ProcsKey::Close].map(|a| hint(KEYS, a)) {
                    let label = format!(" {}", h.label);
                    let kw = (width(h.key) + width(&label)) as u16;
                    keys.push((lines.len() as u16, x, kw, h.code));
                    spans.extend([
                        Span::styled(h.key, key()),
                        Span::styled(label, muted()),
                        Span::raw("   "),
                    ]);
                    x += kw + 3;
                }
                lines.push(Line::from(spans));
            }
        }
    }
    let h = (lines.len() as u16 + 4).min(area.height);
    let rect = centered(area, w, h);
    open_modal(f, &mut out.hits, area, rect);
    let block = modal_block(vec![
        Span::styled("processes in ", title()),
        Span::styled(trunc(&v.name, iw.saturating_sub(13)), bold()),
    ]);
    let inner = block.inner(rect);
    f.render_widget(Paragraph::new(lines).block(block), rect);
    for (line, x, kw, code) in keys {
        let r = Rect::new(inner.x + x, inner.y + line, kw, 1).intersection(inner);
        if !r.is_empty() {
            out.hits.push((r, Hit::Key(code, KeyModifiers::NONE)));
        }
    }
    if let Some((line, b1w, b2w, bw)) = buttons {
        let bx = inner.x + (iw.saturating_sub(bw)) as u16;
        let by = inner.y + line;
        if by < inner.bottom() {
            out.hits.push((Rect::new(bx, by, b1w, 1), key_hit('y')));
            out.hits.push((
                Rect::new(bx + b1w + 2, by, b2w, 1),
                Hit::Key(KeyCode::Char('n'), KeyModifiers::NONE),
            ));
        }
    }
}

/// "Ghostty › claude", "tmux", "no app": where a process runs.
fn runs_in(p: &clove_core::CloneProcess) -> String {
    match (&p.app, &p.via) {
        (Some(a), Some(v)) => format!("{a} › {v}"),
        (Some(a), None) => a.clone(),
        (None, Some(v)) => v.clone(),
        (None, None) => "no app".into(),
    }
}
