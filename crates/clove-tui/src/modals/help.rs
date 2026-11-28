//! Every key, by topic.

use crate::app::{App, Effect};
use crate::model::Modal;
use crate::theme::*;
use crate::ui::*;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

pub fn help_key(k: KeyEvent) -> (Option<Modal>, Vec<Effect>) {
    let close = matches!(
        k.code,
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('?') | KeyCode::Enter
    );
    ((!close).then_some(Modal::Help), vec![])
}

// ---- drawing -----------------------------------------------------------

pub fn hints() -> Vec<Hint> {
    vec![("esc", "close", KeyCode::Esc)]
}

pub fn draw(f: &mut Frame, app: &mut App, area: Rect) {
    let sections: [(&str, &[(&str, &str)]); 5] = [
        (
            "clones",
            &[
                ("⏎", "cd into it and quit"),
                ("n", "new clone on a branch"),
                ("d", "remove (asks first)"),
                ("space", "mark; d removes marked, esc unmarks"),
                ("m / u", "mount / unmount"),
                ("U / X", "update to latest base / abort"),
                ("o", "open in $EDITOR"),
                ("v", "see its changes (diff)"),
                ("p", "processes using it · stop them"),
                ("J", "agent sessions in it · join one"),
                ("t", "how fast clones come (timings)"),
                ("N", "rename (its branch may follow)"),
                ("/", "filter by name or branch"),
                ("↑↓ jk", "move · wheel scrolls"),
            ],
        ),
        (
            "checkpoints and forks",
            &[
                ("c", "checkpoint · worktree: make a clone"),
                ("b", "rewind to a checkpoint"),
                ("f", "fork: a new clone, a copy of it now"),
                ("← → *", "fold / unfold forks · * all"),
            ],
        ),
        (
            "golden image",
            &[
                ("r", "refresh to latest base"),
                ("i", "build it (first time)"),
                ("l", "watch the last operation"),
            ],
        ),
        (
            "anywhere",
            &[
                ("tab [ ] 1-9", "switch repository"),
                ("A", "add a repo clove doesn't manage yet"),
                ("s", "settings, service"),
                ("g", "cleanup: merged clones/worktrees"),
                ("L", "log: what clove removed, and why"),
                ("D", "doctor"),
                ("K", "check for a new clove / upgrade"),
                ("ctrl-r", "reload now, recheck PRs"),
                ("q esc", "quit"),
            ],
        ),
        (
            "panels",
            &[
                ("< > / { }", "move the detail / sidebar border"),
                ("=", "reset sizes · or double-click"),
            ],
        ),
    ];
    let mut lines = vec![];
    for (i, (name, keys)) in sections.iter().enumerate() {
        if i > 0 {
            lines.push(Line::from(""));
        }
        lines.push(Line::from(Span::styled(
            name.to_uppercase(),
            muted().add_modifier(Modifier::BOLD),
        )));
        for (k, d) in keys.iter() {
            lines.push(Line::from(vec![
                Span::styled(format!("{k:>12}"), key()),
                Span::raw("   "),
                Span::raw(*d),
            ]));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "rows, tabs and hints are clickable; borders drag",
        muted(),
    )));
    let h = lines.len() as u16 + 4;
    let rect = centered(area, 56, h);
    open_modal(f, &mut app.hits, area, rect);
    let block = modal_block(vec![Span::styled("keys", title())]);
    f.render_widget(Paragraph::new(lines).block(block), rect);
}
