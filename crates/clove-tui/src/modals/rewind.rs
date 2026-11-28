//! Picks a checkpoint to put a clone back to, and asks before forcing a
//! rewind of a clone in use.

use crate::app::{App, Effect};
use crate::fmt::{self, pad, trunc, width};
use crate::jobs::Finish;
use crate::keys::{ASK, Ask, Binding, Hint, Key::Any, bind, find, hint};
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

/// Picks a checkpoint to rewind a clone to.
#[derive(Debug, Clone)]
pub struct RewindView {
    pub name: String,
    /// Newest first; None while loading.
    pub list: Option<Result<Vec<clove_core::CheckpointInfo>, String>>,
    pub cursor: usize,
    /// The rewind was refused because these use the clone: (checkpoint, who).
    pub busy: Option<(String, Vec<String>)>,
    /// Cancel has focus in the in-use question (else force).
    pub focus_cancel: bool,
}

impl App {
    /// `b`: pick a checkpoint of the selected clone to rewind it to.
    pub(crate) fn open_rewind(&mut self) -> Vec<Effect> {
        let Some(root) = self.root() else { return vec![] };
        let Some(c) = self.selected_clone().cloned() else {
            return vec![];
        };
        if self.busy(&c.name).is_some() {
            return vec![];
        }
        if c.checkpoints == 0 {
            self.toast(
                ToastKind::Info,
                format!("{} has no checkpoints: c makes one", c.name),
            );
            return vec![];
        }
        self.modal = Some(Modal::Rewind(RewindView {
            name: c.name.clone(),
            list: None,
            cursor: 0,
            busy: None,
            focus_cancel: false,
        }));
        vec![Effect::LoadCheckpoints { root, name: c.name }]
    }

    pub(crate) fn rewind_key(&mut self, mut v: RewindView, k: KeyEvent) -> (Option<Modal>, Vec<Effect>) {
        if let Some((id, _)) = v.busy.clone() {
            return match find(ASK, k) {
                Some(Ask::No) => (None, vec![]),
                Some(Ask::Swap) => {
                    v.focus_cancel = !v.focus_cancel;
                    (Some(Modal::Rewind(v)), vec![])
                }
                Some(Ask::Press) if v.focus_cancel => (None, vec![]),
                Some(Ask::Press | Ask::Yes) => {
                    let task = Task::Rewind {
                        name: v.name.clone(),
                        id,
                        force: true,
                    };
                    (None, self.spawn(task, After::Nothing))
                }
                Some(Ask::Force) | None => (Some(Modal::Rewind(v)), vec![]),
            };
        }
        let n = match &v.list {
            Some(Ok(l)) => l.len(),
            _ => 0,
        };
        match find(KEYS, k) {
            Some(Pick::Close) => return (None, vec![]),
            Some(Pick::Move(d)) => v.cursor = v.cursor.saturating_add_signed(d).min(n.saturating_sub(1)),
            Some(Pick::Top) => v.cursor = 0,
            Some(Pick::Bottom) => v.cursor = n.saturating_sub(1),
            Some(Pick::Choose) => {
                let Some(Ok(list)) = &v.list else {
                    return (Some(Modal::Rewind(v)), vec![]);
                };
                let Some(cp) = list.get(v.cursor) else {
                    return (Some(Modal::Rewind(v)), vec![]);
                };
                let task = Task::Rewind {
                    name: v.name.clone(),
                    id: cp.meta.id.clone(),
                    force: false,
                };
                return (None, self.spawn(task, After::Nothing));
            }
            None => {}
        }
        (Some(Modal::Rewind(v)), vec![])
    }

    pub(crate) fn on_checkpoints(
        &mut self,
        root: PathBuf,
        name: String,
        result: Result<Vec<clove_core::CheckpointInfo>, String>,
    ) {
        if let Some(Modal::Rewind(v)) = &mut self.modal
            && v.name == name
            && self.repos.get(self.repo_idx).is_some_and(|r| r.root == root)
        {
            v.cursor = 0;
            v.list = Some(result);
        }
    }

    /// A rewind refused because the clone is in use: say who, offer force.
    /// False when the failure is another one, or another modal is open.
    pub(crate) fn rewind_refused(&mut self, task: &Task, e: &TaskError) -> bool {
        let Task::Rewind {
            name,
            id,
            force: false,
        } = task
        else {
            return false;
        };
        let Some(r @ clove_core::Refusal::Busy { .. }) = &e.refusal else {
            return false;
        };
        if self.modal.is_some() {
            return false;
        }
        self.modal = Some(Modal::Rewind(RewindView {
            name: name.clone(),
            list: None,
            cursor: 0,
            busy: Some((id.clone(), r.users())),
            focus_cancel: false,
        }));
        true
    }
}

pub fn rewound(rw: clove_core::Rewound, fin: &mut Finish) -> String {
    let mut s = format!("{} is back at {}", rw.clone, rw.to);
    if rw.saved.is_some() {
        s.push_str("; b, then before-rewind, undoes it");
    }
    fin.ok(s)
}

// ---- background work ---------------------------------------------------

/// A clone's checkpoints, newest first.
pub fn load_checkpoints(tx: Sender<Msg>, root: PathBuf, name: String) {
    std::thread::spawn(move || {
        let result = guarded(|| {
            let c = Clove::open(&root).map_err(|e| format!("{e:#}"))?;
            let mut v = c.checkpoints(&name).map_err(|e| format!("{e:#}"))?;
            v.reverse();
            Ok(v)
        });
        let _ = tx.send(Msg::Checkpoints { root, name, result });
    });
}

// ---- drawing -----------------------------------------------------------

/// What a key does in the checkpoint list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Close,
    Move(isize),
    Top,
    Bottom,
    Choose,
}

pub const KEYS: &[Binding<Pick>] = &[
    bind(&[Any(Down), Any(Char('j'))], "↑↓", "pick", Pick::Move(1)),
    bind(&[Any(Up), Any(Char('k'))], "↑", "pick", Pick::Move(-1)),
    bind(&[Any(Home)], "home", "first", Pick::Top),
    bind(&[Any(End)], "end", "last", Pick::Bottom),
    bind(&[Any(Enter), Any(Char('y'))], "⏎", "rewind", Pick::Choose),
    bind(
        &[Any(Esc), Any(Char('q')), Any(Char('b'))],
        "esc",
        "cancel",
        Pick::Close,
    ),
];

pub fn hints(v: &RewindView) -> Vec<Hint> {
    if v.busy.is_some() {
        let press = hint(ASK, Ask::Press);
        return vec![
            press.label(if v.focus_cancel { "cancel" } else { "force rewind" }),
            hint(ASK, Ask::Swap),
            hint(ASK, Ask::No),
        ];
    }
    [Pick::Move(1), Pick::Choose, Pick::Close]
        .map(|a| hint(KEYS, a))
        .to_vec()
}

/// The rewind picker: a clone's checkpoints, newest first; or, after a
/// refusal, who uses the clone and whether to rewind anyway.
pub fn draw(f: &mut Frame, app: &App, out: &mut Drawn, area: Rect, v: &RewindView) {
    let w: u16 = 64;
    let iw = (w - 6) as usize;
    let mut lines = vec![];
    let mut buttons = None;
    if let Some((id, who)) = &v.busy {
        let head = format!("! {} is in use, so it can't go back to {id} safely", v.name);
        for l in fmt::wrap(&head, iw) {
            lines.push(Line::from(Span::styled(
                l,
                fg(AMBER).add_modifier(Modifier::BOLD),
            )));
        }
        if who.is_empty() {
            lines.push(Line::from(Span::styled(
                "  a shell, editor or dev server has files open in it",
                muted(),
            )));
        }
        for p in who.iter().take(8) {
            lines.push(Line::from(Span::raw(format!(
                "  {}",
                trunc(p, iw.saturating_sub(2))
            ))));
        }
        if who.len() > 8 {
            lines.push(Line::from(Span::styled(
                format!("  and {} more", who.len() - 8),
                muted(),
            )));
        }
        lines.push(Line::from(""));
        for l in fmt::wrap(
            "close them and rewind again, or force it: they lose their open files, and a shell inside needs `cd $PWD`",
            iw,
        ) {
            lines.push(Line::from(Span::styled(l, muted())));
        }
        lines.push(Line::from(""));
        let b1 = button("force rewind", !v.focus_cancel, true);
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
        for l in fmt::wrap(
            "puts its files, index and branch back as they were; what it replaces is kept as before-rewind",
            iw,
        ) {
            lines.push(Line::from(Span::styled(l, muted())));
        }
        lines.push(Line::from(""));
        match &v.list {
            None => lines.push(Line::from(Span::styled(
                format!("{} reading checkpoints", spinner(app.now_ms)),
                muted(),
            ))),
            Some(Err(e)) => {
                for l in fmt::wrap(&format!("✗ {e}"), iw) {
                    lines.push(Line::from(Span::styled(l, fg(RED))));
                }
            }
            Some(Ok(list)) if list.is_empty() => {
                lines.push(Line::from(Span::styled("no checkpoints: c makes one", muted())))
            }
            Some(Ok(list)) => {
                let (aw, sw) = (8, 7);
                let idw = list
                    .iter()
                    .map(|c| width(&c.meta.id))
                    .max()
                    .unwrap_or(4)
                    .min(iw.saturating_sub(aw + sw + 6));
                for (i, cp) in list.iter().enumerate() {
                    let on = i == v.cursor.min(list.len() - 1);
                    let cursor = if on {
                        Span::styled("› ", fg(BOTTLE).add_modifier(Modifier::BOLD))
                    } else {
                        Span::raw("  ")
                    };
                    let age = format!(
                        "{} ago",
                        fmt::age(app.now_unix.saturating_sub(cp.meta.created_at))
                    );
                    let mut spans = vec![
                        cursor,
                        Span::styled(pad(&cp.meta.id, idw), if on { bold() } else { Style::new() }),
                        Span::styled(format!("  {age:>aw$}"), muted()),
                        Span::raw(format!("  {:>sw$}", fmt::bytes(cp.own_bytes))),
                    ];
                    if cp.meta.auto {
                        let used = 2 + idw + 2 + aw + 2 + sw;
                        spans.push(Span::styled(
                            trunc("  undoes the last rewind", iw.saturating_sub(used)),
                            muted(),
                        ));
                    }
                    lines.push(Line::from(spans));
                }
            }
        }
    }
    let h = lines.len() as u16 + 4;
    let rect = centered(area, w, h);
    open_modal(f, &mut out.hits, area, rect);
    let block = modal_block(vec![
        Span::styled("rewind ", title()),
        Span::styled(trunc(&v.name, iw.saturating_sub(7)), bold()),
    ]);
    let inner = block.inner(rect);
    f.render_widget(Paragraph::new(lines).block(block), rect);
    if let Some((line, b1w, b2w, bw)) = buttons {
        let bx = inner.x + (iw.saturating_sub(bw)) as u16;
        let by = inner.y + line;
        if by < inner.bottom() {
            out.hits.push((Rect::new(bx, by, b1w, 1), key_hit('y')));
            out.hits.push((
                Rect::new(bx + b1w + 2, by, b2w, 1),
                Hit::Key(KeyCode::Esc, KeyModifiers::NONE),
            ));
        }
    }
}
