//! What clove removed in this repo, and why (`clove log`).

use crate::app::{App, Effect};
use crate::fmt::{self, pad, width};
use crate::keys::{Binding, Hint, Key::Any, bind, find, hint};
use crate::layout::{inner_width, modal_block, modal_width, open_modal, scrollbar, tall_modal_rect};
use crate::model::*;
use crate::theme::*;
use crate::tooltip::{SpanTips, cut};
use crate::ui::Drawn;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode::*, KeyEvent};
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

/// What clove removed in this repo (`clove log`).
#[derive(Debug, Clone, Default)]
pub struct RemovalsView {
    pub scroll: Smooth,
}

impl RemovalsView {
    /// Scrolls by the key's binding in `keys`; false when it closes the view.
    pub fn key(&mut self, keys: &[Binding<Scroll>], k: KeyEvent) -> bool {
        match find(keys, k) {
            Some(Scroll::Close) => return false,
            Some(Scroll::Lines(n)) => self.scroll.set(self.scroll.target().saturating_add_signed(n)),
            Some(Scroll::Page(n)) => self
                .scroll
                .set(self.scroll.target().saturating_add_signed(10 * n)),
            None => {}
        }
        true
    }
}

impl App {
    pub(crate) fn removals_key(&mut self, mut v: RemovalsView, k: KeyEvent) -> (Option<Modal>, Vec<Effect>) {
        if !v.key(KEYS, k) {
            return (None, vec![]);
        }
        (Some(Modal::Removals(v)), vec![])
    }

    /// The wheel over the log or the timings: both scroll the same way.
    pub(crate) fn removals_wheel(&mut self, d: isize) {
        if let Some(Modal::Removals(v) | Modal::Stats(v)) = &mut self.modal {
            let t = v.scroll.target() as isize + d * 2;
            v.scroll.set(t.max(0) as usize);
        }
    }
}

// ---- drawing -----------------------------------------------------------

/// What a key does in a view that only scrolls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scroll {
    Close,
    Lines(isize),
    Page(isize),
}

/// The log's keys; the timings' are the same but for the key that opened them.
pub const KEYS: &[Binding<Scroll>] = &[
    bind(&[Any(Down), Any(Char('j'))], "↑↓", "scroll", Scroll::Lines(1)),
    bind(&[Any(Up), Any(Char('k'))], "↑", "scroll", Scroll::Lines(-1)),
    bind(&[Any(PageDown), Any(Char(' '))], "pgdn", "page", Scroll::Page(1)),
    bind(&[Any(PageUp)], "pgup", "page", Scroll::Page(-1)),
    bind(
        &[Any(Esc), Any(Char('q')), Any(Char('L')), Any(Enter)],
        "esc",
        "close",
        Scroll::Close,
    ),
];

pub fn hints() -> Vec<Hint> {
    vec![hint(KEYS, Scroll::Lines(1)), hint(KEYS, Scroll::Close)]
}

/// `clove log` for this repo: when, by what, what, why, and how to get the
/// branch back.
/// The view's width, when the terminal has room.
const W: u16 = 96;

pub fn draw(f: &mut Frame, app: &App, out: &mut Drawn, area: Rect, v: &RemovalsView) {
    use clove_core::history::{By, Kind};
    let w = modal_width(area, W);
    let iw = inner_width(w);
    let mut lines: Vec<Line> = vec![];
    let mut tips = SpanTips::default();
    let history = app.current().map(|d| d.history.clone()).unwrap_or_default();
    if history.is_empty() {
        for line in fmt::wrap(
            "nothing removed yet. Removals by hand, by prune, by auto-prune and by coding agents land here.",
            iw,
        ) {
            lines.push(Line::from(Span::styled(line, muted())));
        }
    }
    let nw = history.iter().map(|e| width(&e.name)).max().unwrap_or(4).min(28);
    for e in &history {
        let when = clove_core::history::ago(app.now_unix.saturating_sub(e.at));
        let what = match e.by {
            By::Hand => "removed",
            By::Prune => "pruned",
            By::AutoPrune => "auto-pruned",
            By::ClaudeHook => "by Claude",
            By::OpencodeHook => "by OpenCode",
        };
        let (name, t) = cut(&e.name, nw);
        tips.add(lines.len(), 3, t);
        let mut s = vec![
            Span::styled(pad(&when, 9), muted()),
            Span::styled(
                pad(what, 12),
                if e.by == By::AutoPrune { fg(AMBER) } else { muted() },
            ),
            Span::styled(pad(&name, nw), bold()),
        ];
        if e.kind == Kind::Worktree {
            s.push(Span::styled(" worktree", muted()));
        }
        let rest = iw.saturating_sub(9 + 12 + nw + 2);
        let why = match (&e.reason, &e.branch) {
            (Some(r), _) => r.clone(),
            (None, Some(b)) => b.clone(),
            (None, None) => "detached".into(),
        };
        let (why, t) = cut(&why, rest);
        tips.add(lines.len(), s.len() + 1, t);
        s.push(Span::raw("  "));
        s.push(Span::styled(why, muted()));
        lines.push(Line::from(s));
        if let Some(cmd) = e.restore() {
            let (c, t) = cut(&cmd, iw.saturating_sub(23));
            tips.add(lines.len(), 2, t);
            lines.push(Line::from(vec![
                Span::raw(" ".repeat(21)),
                Span::styled("branch back ", muted()),
                Span::styled(c, key()),
            ]));
        }
    }
    let rect = tall_modal_rect(area, w, lines.len());
    open_modal(f, &mut out.hits, area, rect);
    let block = modal_block(vec![Span::styled("removed · clove log", title())]);
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let view = inner.height as usize;
    let len = lines.len();
    let mut scroll = v.scroll;
    scroll.clamp(view, len);
    let off = scroll.offset().min(len.saturating_sub(view));
    out.scrolled.modal = Some(scroll);
    tips.place(&lines, inner, off, &mut out.tips);
    let visible: Vec<Line> = lines.into_iter().skip(off).take(view).collect();
    f.render_widget(Paragraph::new(visible), inner);
    out.hits.push((rect, Hit::ScrollRemovals));
    scrollbar(
        f,
        Rect::new(rect.right() - 1, inner.y, 1, inner.height),
        off,
        view,
        len,
    );
}
