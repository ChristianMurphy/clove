//! Names a fork of a clone: a new clone, a copy of it as it is now.

use crate::app::{App, Effect};
use crate::fmt::{self, trunc, width};
use crate::model::*;
use crate::theme::*;
use crate::tooltip::cut_left;
use crate::ui::*;
use clove_core::repo::sanitize_name;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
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
        if self.refs_root != self.root() {
            self.refs.clear();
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
    pub fn fork_name(&self, from: &str, branch: Option<&str>) -> String {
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

    pub(crate) fn clone_exists(&self, name: &str) -> bool {
        self.current()
            .is_some_and(|d| d.clones.iter().any(|c| c.name == name))
    }

    pub(crate) fn local_branch(&self, b: &str) -> bool {
        self.refs_root == self.root() && self.refs.iter().any(|r| r.kind == RefKind::Local && r.name == b)
    }

    /// What the fork form will make: (name · branch, or an error).
    pub fn fork_preview(&self, f: &ForkForm) -> Result<String, String> {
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
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let i = &mut f.name;
        match k.code {
            KeyCode::Esc => return (None, vec![]),
            KeyCode::Enter => {
                if let Err(e) = self.fork_preview(&f) {
                    self.toast(ToastKind::Err, e);
                    return (Some(Modal::Fork(f)), vec![]);
                }
                let task = Task::Fork {
                    from: f.from.clone(),
                    name: f.name.text.trim().to_string(),
                };
                return (None, self.spawn(task, After::Nothing));
            }
            KeyCode::Left => i.left(),
            KeyCode::Right => i.right(),
            KeyCode::Home => i.home(),
            KeyCode::End => i.end(),
            KeyCode::Backspace => i.backspace(),
            KeyCode::Delete => i.delete(),
            KeyCode::Char('a') if ctrl => i.home(),
            KeyCode::Char('e') if ctrl => i.end(),
            KeyCode::Char('u') if ctrl => i.set(""),
            KeyCode::Char('w') if ctrl => i.delete_word(),
            KeyCode::Char(c) if !ctrl && !c.is_whitespace() => i.insert(c),
            _ => return (Some(Modal::Fork(f)), vec![]),
        }
        f.auto = None;
        (Some(Modal::Fork(f)), vec![])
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
}

// ---- drawing -----------------------------------------------------------

pub fn hints() -> Vec<Hint> {
    use KeyCode::*;
    vec![("⏎", "fork", Enter), ("esc", "cancel", Esc)]
}

/// The fork form: a name, prefilled, and what it will make.
pub fn draw(f: &mut Frame, app: &mut App, area: Rect, form: &ForkForm) {
    let w: u16 = 64;
    let iw = (w - 6) as usize;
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
    let h = lines.len() as u16 + 4;
    let rect = centered(area, w, h);
    open_modal(f, &mut app.hits, area, rect);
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
