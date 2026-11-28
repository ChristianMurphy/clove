//! Every key, by topic.

use crate::app::{App, Effect};
use crate::keys::{self, Binding, Hint, Key::Any, bind, find, hint};
use crate::list::MAIN;
use crate::model::Modal;
use crate::theme::*;
use crate::ui::*;
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode::*;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

pub fn help_key(k: KeyEvent) -> (Option<Modal>, Vec<Effect>) {
    let close = find(KEYS, k).is_some();
    ((!close).then_some(Modal::Help), vec![])
}

// ---- drawing -----------------------------------------------------------

pub const KEYS: &[Binding<()>] = &[bind(
    &[Any(Esc), Any(Char('q')), Any(Char('?')), Any(Enter)],
    "esc",
    "close",
    (),
)];

pub fn hints() -> Vec<Hint> {
    vec![hint(KEYS, ())]
}

pub fn draw(f: &mut Frame, app: &mut App, area: Rect) {
    let mut lines = vec![];
    for (i, (name, rows)) in keys::help(MAIN).into_iter().enumerate() {
        if i > 0 {
            lines.push(Line::from(""));
        }
        lines.push(Line::from(Span::styled(
            name.to_uppercase(),
            muted().add_modifier(Modifier::BOLD),
        )));
        for h in rows {
            lines.push(Line::from(vec![
                Span::styled(format!("{:>12}", h.keys), key()),
                Span::raw("   "),
                Span::raw(h.text),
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
