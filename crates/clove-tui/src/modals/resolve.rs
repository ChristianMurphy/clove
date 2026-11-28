//! Offered when an update stops on conflicts: hand them to the resolver?

use crate::app::{App, Effect};
use crate::fmt::{self, trunc_left};
use crate::keys::{Ask, Binding, Hint, Key::Any, bind, find, hint, hit};
use crate::layout::{button, buttons, inner_width, modal_block, modal_rect, modal_width, open_modal};
use crate::model::*;
use crate::theme::*;
use crate::ui::Drawn;
use clove_core::update::{Strategy, resolver_name};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode::*;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use std::path::PathBuf;

/// Asked when an update stops on conflicts: hand them to the resolver?
#[derive(Debug, Clone)]
pub struct ResolveOffer {
    pub root: PathBuf,
    pub name: String,
    pub strategy: clove_core::update::Strategy,
    pub files: Vec<String>,
    /// "Claude" for `claude --model opus`.
    pub who: String,
    /// No has focus (else yes).
    pub focus_no: bool,
}

impl App {
    pub(crate) fn resolve_offer_key(
        &mut self,
        mut o: ResolveOffer,
        k: KeyEvent,
    ) -> (Option<Modal>, Vec<Effect>) {
        match find(KEYS, k) {
            Some(Ask::No) => (None, vec![]),
            Some(Ask::Swap) => {
                o.focus_no = !o.focus_no;
                (Some(Modal::ResolveOffer(o)), vec![])
            }
            Some(Ask::Press) if o.focus_no => (None, vec![]),
            Some(Ask::Press | Ask::Yes) => (
                None,
                vec![Effect::Resolve {
                    root: o.root,
                    name: o.name,
                }],
            ),
            Some(Ask::Force) | None => (Some(Modal::ResolveOffer(o)), vec![]),
        }
    }

    /// An update stopped on conflicts: offers the resolver when one is set
    /// (and nothing else is open). Returns what to tell the user.
    pub(crate) fn conflicted(&mut self, name: &str, strategy: Strategy, files: Vec<String>) -> String {
        let resolver = self.current().and_then(|d| d.config.update.resolver.clone());
        if let (Some(r), Some(root)) = (&resolver, self.current().map(|d| d.root.clone()))
            && self.modal.is_none()
        {
            self.modal = Some(Modal::ResolveOffer(ResolveOffer {
                root,
                name: name.to_string(),
                strategy,
                files: files.clone(),
                who: resolver_name(r),
                focus_no: false,
            }));
        }
        let who = resolver
            .map(|r| format!("R resolves with {}, ", resolver_name(&r)))
            .unwrap_or_default();
        let files = match files.len() {
            1 => files[0].rsplit('/').next().unwrap_or(&files[0]).to_string(),
            n => format!("{n} files"),
        };
        format!(
            "{name}: {} stopped on conflicts ({files}). {who}or fix them, then U continues, X aborts",
            strategy.word(),
        )
    }
}

// ---- drawing -----------------------------------------------------------

pub const KEYS: &[Binding<Ask>] = &[
    bind(&[Any(Char('y')), Any(Char('R'))], "y", "resolve", Ask::Yes),
    bind(&[Any(Enter), Any(Char(' '))], "⏎", "ok", Ask::Press),
    bind(
        &[Any(Right), Any(Left), Any(Tab), Any(BackTab)],
        "←→",
        "move",
        Ask::Swap,
    ),
    bind(&[Any(Esc), Any(Char('n')), Any(Char('q'))], "esc", "no", Ask::No),
];

pub fn hints() -> Vec<Hint> {
    vec![hint(KEYS, Ask::Yes), hint(KEYS, Ask::No)]
}

/// After an update stops on conflicts: hand them to the resolver?
/// The dialog's width, when the terminal has room.
const W: u16 = 66;

pub fn draw(f: &mut Frame, out: &mut Drawn, area: Rect, o: &ResolveOffer) {
    let w = modal_width(area, W);
    let iw = inner_width(w);
    let mut lines = vec![];
    let n = o.files.len();
    for l in fmt::wrap(
        &format!(
            "{}: {} stopped on conflicts in {n} file{}:",
            o.name,
            o.strategy.word(),
            if n == 1 { "" } else { "s" }
        ),
        iw,
    ) {
        lines.push(Line::from(Span::raw(l)));
    }
    for file in o.files.iter().take(6) {
        lines.push(Line::from(Span::styled(
            format!("  {}", trunc_left(file, iw.saturating_sub(2))),
            fg(AMBER),
        )));
    }
    if n > 6 {
        lines.push(Line::from(Span::styled(format!("  and {} more", n - 6), muted())));
    }
    lines.push(Line::from(""));
    for l in fmt::wrap(
        &format!(
            "{} runs in the clone, here: it resolves what's clear, then continues the update, and stops to ask about the rest. No leaves it stopped: R resolves later, U continues once fixed, X aborts.",
            o.who
        ),
        iw,
    ) {
        lines.push(Line::from(Span::styled(l, muted())));
    }
    lines.push(Line::from(""));
    let b1 = button(&format!("resolve with {}", o.who), !o.focus_no, false);
    let b2 = button("no", o.focus_no, false);
    let btns = buttons(
        &mut lines,
        iw,
        vec![(b1, hit(KEYS, Ask::Yes)), (b2, hit(KEYS, Ask::No))],
    );
    let rect = modal_rect(area, w, lines.len());
    open_modal(f, &mut out.hits, area, rect);
    let block = modal_block(vec![Span::styled("conflicts", title())]);
    let inner = block.inner(rect);
    f.render_widget(Paragraph::new(lines).block(block), rect);
    btns.place(inner, &mut out.hits);
}
