//! Turns a plain git worktree into a clone on its branch.

use crate::app::{App, Effect};
use crate::fmt::{self, trunc_left, width};
use crate::model::*;
use crate::theme::*;
use crate::ui::*;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use std::path::PathBuf;

/// Confirms turning a plain worktree into a clone.
#[derive(Debug, Clone)]
pub struct AdoptForm {
    pub name: String,
    pub path: PathBuf,
    pub branch: Option<String>,
    /// Why it can't be adopted (locked, detached, ...), if it can't.
    pub blocker: Option<String>,
    /// Uncommitted changes that move to the clone (via a stash).
    pub changes: usize,
    /// Cancel has focus (else convert).
    pub focus_cancel: bool,
}

impl App {
    pub(crate) fn open_adopt(&mut self) {
        let Some(w) = self.selected_worktree().cloned() else {
            if self.selected_clone().is_some() {
                self.toast(
                    ToastKind::Info,
                    "c turns a plain git worktree into a clone; this is one already",
                );
            }
            return;
        };
        if self.busy_worktree(&w.path).is_some() {
            return;
        }
        if !self.has_golden() {
            self.toast(ToastKind::Info, "build the golden image first: press i");
            return;
        }
        let blocker = w.adopt_blocker();
        self.modal = Some(Modal::Adopt(AdoptForm {
            changes: if w.dirty == Some(true) {
                w.changes_total.max(1)
            } else {
                0
            },
            name: w.name,
            path: w.path,
            branch: w.branch,
            blocker,
            focus_cancel: false,
        }));
    }

    pub(crate) fn adopt_key(&mut self, mut f: AdoptForm, k: KeyEvent) -> (Option<Modal>, Vec<Effect>) {
        match k.code {
            KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('q') => (None, vec![]),
            KeyCode::Left
            | KeyCode::Right
            | KeyCode::Tab
            | KeyCode::BackTab
            | KeyCode::Up
            | KeyCode::Down => {
                f.focus_cancel = !f.focus_cancel;
                (Some(Modal::Adopt(f)), vec![])
            }
            KeyCode::Enter | KeyCode::Char(' ') if f.focus_cancel => (None, vec![]),
            KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Char('y') => {
                if let Some(b) = &f.blocker {
                    self.toast(ToastKind::Err, b.clone());
                    return (Some(Modal::Adopt(f)), vec![]);
                }
                let task = Task::Adopt {
                    path: f.path.clone(),
                    name: f.name.clone(),
                };
                (None, self.spawn(task, After::Nothing))
            }
            _ => (Some(Modal::Adopt(f)), vec![]),
        }
    }
}

// ---- drawing -----------------------------------------------------------

pub fn hints(a: &AdoptForm) -> Vec<Hint> {
    use KeyCode::*;
    vec![
        if a.focus_cancel {
            ("⏎", "cancel", Enter)
        } else {
            ("⏎", "make clone", Enter)
        },
        ("←→", "move", Right),
        ("esc", "cancel", Esc),
    ]
}

pub fn draw(f: &mut Frame, app: &mut App, area: Rect, a: &AdoptForm) {
    let w: u16 = 64;
    let iw = (w - 6) as usize;
    let mut lines = vec![];
    let mut head = vec![Span::styled(a.name.clone(), bold())];
    if let Some(b) = &a.branch {
        head.push(Span::styled("  on ", muted()));
        head.push(Span::styled(b.clone(), fg(PLUM)));
    }
    lines.push(Line::from(head));
    lines.push(Line::from(Span::styled(
        trunc_left(&fmt::tilde(&a.path), iw),
        muted(),
    )));
    lines.push(Line::from(""));
    for l in fmt::wrap(
        "makes a clove clone on the same branch, then removes this worktree with `git worktree remove`. Ignored files in it (build output, .env) go with it. If the clone fails, the worktree stays as it was.",
        iw,
    ) {
        lines.push(Line::from(Span::styled(l, muted())));
    }
    if a.changes > 0 && a.blocker.is_none() {
        lines.push(Line::from(""));
        let n = a.changes;
        for l in fmt::wrap(
            &format!(
                "→ its {n} uncommitted change{} move{} to the clone (through a git stash, untracked files too)",
                if n == 1 { "" } else { "s" },
                if n == 1 { "s" } else { "" }
            ),
            iw,
        ) {
            lines.push(Line::from(Span::styled(l, fg(SAGE))));
        }
    }
    if let Some(b) = &a.blocker {
        lines.push(Line::from(""));
        for l in fmt::wrap(&format!("✗ {b}"), iw) {
            lines.push(Line::from(Span::styled(
                l,
                fg(AMBER).add_modifier(Modifier::BOLD),
            )));
        }
    }
    lines.push(Line::from(""));
    let b1 = button("make clone", !a.focus_cancel, false);
    let b2 = button("cancel", a.focus_cancel, false);
    let (b1w, b2w) = (width(&b1.content) as u16, width(&b2.content) as u16);
    let bw = (b1w + 2 + b2w) as usize;
    let btn_line = lines.len() as u16;
    lines.push(Line::from(vec![
        Span::raw(" ".repeat(iw.saturating_sub(bw))),
        b1,
        Span::raw("  "),
        b2,
    ]));
    let h = lines.len() as u16 + 4;
    let rect = centered(area, w, h);
    open_modal(f, &mut app.hits, area, rect);
    let block = modal_block(vec![
        Span::styled("make a clone of ", title()),
        Span::styled(a.name.clone(), bold()),
    ]);
    let inner = block.inner(rect);
    f.render_widget(Paragraph::new(lines).block(block), rect);
    let bx = inner.x + (iw.saturating_sub(bw)) as u16;
    let by = inner.y + btn_line;
    if by < inner.bottom() {
        app.hits.push((Rect::new(bx, by, b1w, 1), key_hit('y')));
        app.hits.push((
            Rect::new(bx + b1w + 2, by, b2w, 1),
            Hit::Key(KeyCode::Esc, KeyModifiers::NONE),
        ));
    }
}
