//! Names a fork of a clone: a new clone, a copy of it as it is now.

use crate::app::{App, Effect};
use crate::fmt::{self, trunc, width};
use crate::jobs::Finish;
use crate::keys::{Binding, Hint, Key::Any, bind, find, hint};
use crate::layout::{inner_width, modal_block, modal_rect, open_modal};
use crate::lineage;
use crate::model::*;
use crate::theme::*;
use crate::tooltip::cut_left;
use crate::ui::Drawn;
use clove_core::repo::sanitize_name;
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode::*;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Position, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

/// Names a fork of a clone.
#[derive(Debug, Clone)]
pub struct ForkForm {
    pub from: String,
    /// The source's branch: the fork's is `<branch>-<suffix>`.
    pub branch: Option<String>,
    pub name: Input,
    /// The name it was prefilled with, while the user hasn't typed.
    pub auto: Option<String>,
}

impl App {
    /// `f`: name a fork of the selected clone, prefilled with the next free
    /// `<name>-a`..`z` (as `clove fork` picks it).
    pub(crate) fn open_fork(&mut self) -> Vec<Effect> {
        let Some(c) = self.selected_clone().cloned() else {
            return vec![];
        };
        if self.busy(&c.name).is_some() {
            return vec![];
        }
        if self.branches.root != self.root() {
            self.branches.refs.clear();
        }
        let auto = self.fork_name(&c.name, c.branch.as_deref());
        self.modal = Some(Modal::Fork(ForkForm {
            from: c.name,
            branch: c.branch,
            name: Input::new(&auto),
            auto: Some(auto),
        }));
        vec![Effect::LoadRefs]
    }

    /// The first `<from>-<a..z, 2..99>` that names no clone and whose branch
    /// isn't taken (by the refs known so far).
    fn fork_name(&self, from: &str, branch: Option<&str>) -> String {
        let suffixes = (b'a'..=b'z')
            .map(|c| (c as char).to_string())
            .chain((2..100).map(|n| n.to_string()));
        for s in suffixes {
            let name = format!("{from}-{s}");
            let b = match branch {
                Some(b) => format!("{b}-{s}"),
                None => name.clone(),
            };
            if !self.clone_exists(&name) && !self.local_branch(&b) {
                return name;
            }
        }
        format!("{from}-fork")
    }

    fn clone_exists(&self, name: &str) -> bool {
        self.current()
            .is_some_and(|d| d.clones.iter().any(|c| c.name == name))
    }

    fn local_branch(&self, b: &str) -> bool {
        self.branches.root == self.root()
            && self
                .branches
                .refs
                .iter()
                .any(|r| r.kind == RefKind::Local && r.name == b)
    }

    /// What the fork form will make: (name · branch, or an error).
    fn fork_preview(&self, f: &ForkForm) -> Result<String, String> {
        let name = f.name.text.trim();
        if name.is_empty() {
            return Err("name the fork".into());
        }
        let clean = sanitize_name(name);
        if clean != name {
            return Err(format!(
                "clone names take letters, digits, `.`, `_` and `-` (try `{clean}`)"
            ));
        }
        if self.clone_exists(name) {
            return Err(format!("clone `{name}` already exists"));
        }
        let branch = match &f.branch {
            Some(b) => format!("{b}-{}", clove_core::checkpoint::fork_suffix(&f.from, name)),
            None => name.to_string(),
        };
        if self.local_branch(&branch) {
            return Err(format!("branch `{branch}` already exists"));
        }
        Ok(format!(
            "{name} on new branch {branch} · a copy of {}, uncommitted files too",
            f.from
        ))
    }

    pub(crate) fn fork_key_input(&mut self, mut f: ForkForm, k: KeyEvent) -> (Option<Modal>, Vec<Effect>) {
        match find(KEYS, k) {
            Some(ForkKey::Cancel) => (None, vec![]),
            Some(ForkKey::Fork) => {
                if let Err(e) = self.fork_preview(&f) {
                    self.toast(ToastKind::Err, e);
                    return (Some(Modal::Fork(f)), vec![]);
                }
                let task = Task::Fork {
                    from: f.from.clone(),
                    name: f.name.text.trim().to_string(),
                };
                (None, self.spawn(task, After::Nothing))
            }
            None => {
                let space = matches!(k.code, KeyCode::Char(c) if c.is_whitespace());
                if !space && f.name.edit(k).is_some() {
                    f.auto = None;
                }
                (Some(Modal::Fork(f)), vec![])
            }
        }
    }

    /// A prefilled fork name may now clash with a branch: pick again.
    pub(crate) fn refs_changed_for_fork(&mut self) {
        if let Some(Modal::Fork(f)) = &self.modal
            && f.auto.as_deref() == Some(f.name.text.as_str())
        {
            let auto = self.fork_name(&f.from, f.branch.as_deref());
            if let Some(Modal::Fork(f)) = &mut self.modal {
                f.name.set(&auto);
                f.auto = Some(auto);
            }
        }
    }

    /// A fork is ready: selected, with the lineage it lands in unfolded.
    pub(crate) fn forked(&mut self, id: u64, info: clove_core::CloneInfo, fin: &mut Finish) -> String {
        let Some(job) = self.job_mut(id) else {
            return String::new();
        };
        job.path = Some(info.path.clone());
        let from = job.target().unwrap_or("").to_string();
        let repo = job.repo.clone();
        let s = fin.ok(format!(
            "forked {from} as {} in {}",
            info.name,
            fmt::secs(info.total_ms)
        ));
        self.list.pending_select = Some(info.name);
        let mut up: Vec<String> = vec![from.clone()];
        if let Some(d) = self.data.get(&repo) {
            let f = lineage::Forest::new(&d.clones);
            let mut p = f.parent(&from);
            while let Some(n) = p {
                if up.iter().any(|u| u == n) {
                    break;
                }
                up.push(n.to_string());
                p = f.parent(n);
            }
        }
        let folds = self.folds.entry(repo).or_default();
        for n in &up {
            folds.set(n, true);
        }
        s
    }
}

// ---- drawing -----------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForkKey {
    Fork,
    Cancel,
}

/// Other keys edit the name.
pub const KEYS: &[Binding<ForkKey>] = &[
    bind(&[Any(Enter)], "⏎", "fork", ForkKey::Fork),
    bind(&[Any(Esc)], "esc", "cancel", ForkKey::Cancel),
];

pub fn hints() -> Vec<Hint> {
    vec![hint(KEYS, ForkKey::Fork), hint(KEYS, ForkKey::Cancel)]
}

/// The fork form: a name, prefilled, and what it will make.
/// The form's width.
const W: u16 = 64;

pub fn draw(f: &mut Frame, app: &App, out: &mut Drawn, area: Rect, form: &ForkForm) {
    let iw = inner_width(W);
    let mut lines = vec![];
    let prefix = "name ❯ ";
    let pw = width(prefix);
    let (shown, _) = cut_left(&form.name.text, iw.saturating_sub(pw + 1));
    lines.push(Line::from(vec![
        Span::styled(prefix, key()),
        Span::styled(shown, bold()),
    ]));
    lines.push(Line::from(""));
    match app.fork_preview(form) {
        Ok(p) => {
            for (i, l) in fmt::wrap(&p, iw.saturating_sub(2)).into_iter().enumerate() {
                let lead = if i == 0 { "→ " } else { "  " };
                lines.push(Line::from(vec![
                    Span::styled(lead, fg(BOTTLE)),
                    Span::styled(l, muted()),
                ]));
            }
        }
        Err(e) => {
            for l in fmt::wrap(&format!("✗ {e}"), iw) {
                lines.push(Line::from(Span::styled(l, fg(RED))));
            }
        }
    }
    let rect = modal_rect(area, W, lines.len());
    open_modal(f, &mut out.hits, area, rect);
    let block = modal_block(vec![
        Span::styled("fork ", title()),
        Span::styled(trunc(&form.from, iw.saturating_sub(5)), bold()),
    ]);
    let inner = block.inner(rect);
    f.render_widget(Paragraph::new(lines).block(block), rect);
    let before: String = form.name.text.chars().take(form.name.cursor).collect();
    let cx = width(&before).min(iw.saturating_sub(pw + 1)) as u16;
    if inner.height > 0 {
        f.set_cursor_position(Position::new(inner.x + pw as u16 + cx, inner.y));
    }
}
