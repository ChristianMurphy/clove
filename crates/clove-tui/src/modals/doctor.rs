//! Checks of the setup (`clove doctor`).

use super::log::Scroll;
use crate::app::{App, Effect};
use crate::fmt::{self, pad};
use crate::keys::{Binding, Hint, Key::Any, bind, find, hint};
use crate::layout::{inner_width, modal_block, modal_width, open_modal, scrollbar, tall_modal_rect};
use crate::model::*;
use crate::theme::*;
use crate::tooltip::{SpanTips, cut};
use crate::ui::Drawn;
use clove_core::doctor::{Check, Level};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode::*, KeyEvent};
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

#[derive(Debug, Clone, Default)]
pub struct DoctorView {
    pub checks: Option<Vec<Check>>,
    pub error: Option<String>,
    pub scroll: Smooth,
}

impl App {
    pub(crate) fn doctor_key(&mut self, mut d: DoctorView, k: KeyEvent) -> (Option<Modal>, Vec<Effect>) {
        match find(KEYS, k) {
            Some(Scroll::Close) => return (None, vec![]),
            Some(Scroll::Lines(n)) => d.scroll.set(d.scroll.target().saturating_add_signed(n)),
            Some(Scroll::Page(_)) | None => {}
        }
        (Some(Modal::Doctor(d)), vec![])
    }

    pub(crate) fn doctor_wheel(&mut self, d: isize) {
        if let Some(Modal::Doctor(dv)) = &mut self.modal {
            let t = dv.scroll.target() as isize + d * 2;
            dv.scroll.set(t.max(0) as usize);
        }
    }

    /// `D`: runs the checks and shows them as they come.
    pub(crate) fn open_doctor(&mut self) -> Vec<Effect> {
        self.modal = Some(Modal::Doctor(DoctorView::default()));
        self.spawn(Task::Doctor, After::Nothing)
    }

    pub(crate) fn doctor_failed(&mut self, msg: &str) {
        if let Some(Modal::Doctor(d)) = &mut self.modal {
            d.error = Some(msg.to_string());
        }
    }

    pub(crate) fn doctor_done(&mut self, checks: Vec<Check>) -> String {
        if let Some(Modal::Doctor(d)) = &mut self.modal {
            d.checks = Some(checks);
        }
        String::new()
    }
}

// ---- drawing -----------------------------------------------------------

pub const KEYS: &[Binding<Scroll>] = &[
    bind(&[Any(Down), Any(Char('j'))], "↑↓", "scroll", Scroll::Lines(1)),
    bind(&[Any(Up), Any(Char('k'))], "↑", "scroll", Scroll::Lines(-1)),
    bind(
        &[Any(Esc), Any(Char('q')), Any(Char('D')), Any(Enter)],
        "esc",
        "close",
        Scroll::Close,
    ),
];

pub fn hints() -> Vec<Hint> {
    vec![hint(KEYS, Scroll::Lines(1)), hint(KEYS, Scroll::Close)]
}

/// The view's width, when the terminal has room.
const W: u16 = 84;

pub fn draw(f: &mut Frame, app: &App, out: &mut Drawn, area: Rect, d: &DoctorView) {
    let w = modal_width(area, W);
    let iw = inner_width(w);
    let mut lines: Vec<Line> = vec![];
    let mut tips = SpanTips::default();
    match (&d.checks, &d.error) {
        (_, Some(e)) => lines.push(Line::from(Span::styled(format!("✗ {e}"), fg(RED)))),
        (None, None) => lines.push(Line::from(Span::styled(
            format!("{} checking", spinner(app.now_ms)),
            muted(),
        ))),
        (Some(checks), None) => {
            let nw = 14;
            for c in checks {
                let (icon, color) = match c.level {
                    Level::Ok => ("✓", SAGE),
                    Level::Warn => ("!", AMBER),
                    Level::Fail => ("✗", RED),
                };
                let detail = fmt::wrap(&c.detail, iw.saturating_sub(nw + 3));
                for (i, l) in detail.into_iter().enumerate() {
                    let mut s = vec![];
                    if i == 0 {
                        s.push(Span::styled(
                            format!("{icon} "),
                            fg(color).add_modifier(Modifier::BOLD),
                        ));
                        let (name, t) = cut(&c.name, nw);
                        tips.add(lines.len(), 1, t);
                        s.push(Span::styled(pad(&name, nw), bold()));
                    } else {
                        s.push(Span::raw(" ".repeat(nw + 2)));
                    }
                    s.push(Span::raw(" "));
                    s.push(Span::raw(l));
                    lines.push(Line::from(s));
                }
                if let Some(fix) = &c.fix {
                    let (s, t) = cut(fix, iw.saturating_sub(nw + 7));
                    tips.add(lines.len(), 2, t);
                    lines.push(Line::from(vec![
                        Span::raw(" ".repeat(nw + 3)),
                        Span::styled("fix ", muted()),
                        Span::styled(s, key()),
                    ]));
                }
            }
            let fails = checks.iter().filter(|c| c.level == Level::Fail).count();
            let warns = checks.iter().filter(|c| c.level == Level::Warn).count();
            lines.push(Line::from(""));
            lines.push(match (fails, warns) {
                (0, 0) => Line::from(Span::styled("all good", fg(SAGE))),
                (0, w) => Line::from(Span::styled(
                    format!("{w} warning{}", if w == 1 { "" } else { "s" }),
                    fg(AMBER),
                )),
                (f, _) => Line::from(Span::styled(
                    format!("{f} problem{} to fix", if f == 1 { "" } else { "s" }),
                    fg(RED),
                )),
            });
        }
    }
    let rect = tall_modal_rect(area, w, lines.len());
    open_modal(f, &mut out.hits, area, rect);
    let block = modal_block(vec![Span::styled("doctor", title())]);
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let view = inner.height as usize;
    let len = lines.len();
    let mut scroll = d.scroll;
    scroll.clamp(view, len);
    let off = scroll.offset().min(len.saturating_sub(view));
    out.scrolled.modal = Some(scroll);
    tips.place(&lines, inner, off, &mut out.tips);
    let visible: Vec<Line> = lines.into_iter().skip(off).take(view).collect();
    f.render_widget(Paragraph::new(visible), inner);
    out.hits.push((rect, Hit::ScrollDoctor));
    scrollbar(
        f,
        Rect::new(rect.right() - 1, inner.y, 1, inner.height),
        off,
        view,
        len,
    );
}
