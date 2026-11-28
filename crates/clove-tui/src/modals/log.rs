//! What clove removed in this repo, and why (`clove log`).

use crate::app::{App, Effect};
use crate::fmt::{self, pad, width};
use crate::model::*;
use crate::theme::*;
use crate::tooltip::{SpanTips, cut};
use crate::ui::*;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

/// What clove removed in this repo (`clove log`).
#[derive(Debug, Clone, Default)]
pub struct RemovalsView {
    pub scroll: Smooth,
}

impl App {
    pub(crate) fn removals_key(&mut self, mut v: RemovalsView, k: KeyEvent) -> (Option<Modal>, Vec<Effect>) {
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('L') | KeyCode::Enter => return (None, vec![]),
            KeyCode::Up | KeyCode::Char('k') => v.scroll.set(v.scroll.target().saturating_sub(1)),
            KeyCode::Down | KeyCode::Char('j') => v.scroll.set(v.scroll.target() + 1),
            KeyCode::PageUp => v.scroll.set(v.scroll.target().saturating_sub(10)),
            KeyCode::PageDown | KeyCode::Char(' ') => v.scroll.set(v.scroll.target() + 10),
            _ => {}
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

pub fn hints() -> Vec<Hint> {
    vec![("↑↓", "scroll", KeyCode::Down), ("esc", "close", KeyCode::Esc)]
}

/// `clove log` for this repo: when, by what, what, why, and how to get the
/// branch back.
pub fn draw(f: &mut Frame, app: &mut App, area: Rect, v: RemovalsView) {
    use clove_core::history::{By, Kind};
    let w = 96.min(area.width.saturating_sub(4));
    let iw = w.saturating_sub(6) as usize;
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
    let h = (lines.len() as u16 + 4).min(area.height.saturating_sub(2));
    let rect = centered(area, w, h);
    open_modal(f, &mut app.hits, area, rect);
    let block = modal_block(vec![Span::styled("removed · clove log", title())]);
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let view = inner.height as usize;
    let len = lines.len();
    let mut scroll = v.scroll;
    scroll.clamp(view, len);
    let off = scroll.offset().min(len.saturating_sub(view));
    if let Some(Modal::Removals(rv)) = &mut app.modal {
        rv.scroll = scroll;
    }
    tips.place(&lines, inner, off, &mut app.tips);
    let visible: Vec<Line> = lines.into_iter().skip(off).take(view).collect();
    f.render_widget(Paragraph::new(visible), inner);
    app.hits.push((rect, Hit::ScrollRemovals));
    scrollbar(
        f,
        Rect::new(rect.right() - 1, inner.y, 1, inner.height),
        off,
        view,
        len,
    );
}
