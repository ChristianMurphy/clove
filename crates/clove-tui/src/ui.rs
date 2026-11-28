//! Drawing. Every frame is a pure function of [`App`], except that it records
//! clickable regions in `app.hits` and keeps scroll targets in view.

use crate::app::App;
use crate::fmt::{self, pad, trunc, trunc_left, width};
use crate::modals::{
    adopt, doctor, fork, gc, help, job, log, new, procs, remove, rename, resolve, rewind, sessions, settings,
    stats,
};
use crate::model::*;
use crate::theme::*;
use crate::tooltip::{SpanTips, Tip, Tooltip, cut, cut_left};
use clove_core::{CloneInfo, OtherWorktree, StatusPart};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Margin, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};

pub fn draw(f: &mut Frame, app: &mut App) {
    app.hits.clear();
    app.tips.clear();
    app.panels.clear();
    fmt::take_cuts();
    let area = f.area();
    if area.width < 60 || area.height < 14 {
        let msg = Paragraph::new(vec![
            Line::from(crate::theme::wordmark()),
            Line::from(Span::styled(
                format!("needs 60×14, have {}×{}", area.width, area.height),
                muted(),
            )),
        ])
        .centered();
        let y = area.height.saturating_sub(2) / 2;
        f.render_widget(msg, Rect::new(area.x, area.y + y, area.width, 2.min(area.height)));
        return;
    }
    let [header, body, footer] =
        Layout::vertical([Constraint::Length(4), Constraint::Min(5), Constraint::Length(1)]).areas(area);
    // Wide terminals get a sidebar with every repo and the global tools;
    // narrow ones keep the repo tabs in the header.
    let sidebar = area.width >= SIDEBAR_MIN_WIDTH;
    draw_header(f, app, header, !sidebar);
    let (body, list) = draw_body(f, app, body, sidebar);
    draw_footer(f, app, footer);
    draw_modal(f, app, area, list);
    draw_toasts(f, app, body);
    tip_cuts(f, app);
    draw_hover(f, app);
    draw_tooltip(f, app);
}

/// Gives every text cut this frame (see `fmt::take_cuts`) a tooltip with its
/// full text where it shows on screen, unless a tip is already there or the
/// spot is behind an open modal. Ambiguous cuts (same shown text, different
/// full texts) are skipped.
fn tip_cuts(f: &mut Frame, app: &mut App) {
    let mut cuts: Vec<(String, String)> = fmt::take_cuts();
    cuts.sort();
    cuts.dedup();
    let buf = f.buffer_mut();
    let area = buf.area;
    for (i, (shown, full)) in cuts.iter().enumerate() {
        let ambiguous = cuts
            .iter()
            .enumerate()
            .any(|(j, (s, fl))| j != i && s == shown && fl != full);
        if ambiguous {
            continue;
        }
        let want: Vec<String> = shown.chars().map(String::from).collect();
        let w = width(shown) as u16;
        for y in area.top()..area.bottom() {
            // Cells left to right, skipping the blank halves of wide chars.
            let row: Vec<(u16, &str)> = (area.left()..area.right())
                .filter_map(|x| buf.cell((x, y)).map(|c| (x, c.symbol())))
                .filter(|(_, s)| !s.is_empty())
                .collect();
            if row.len() < want.len() {
                continue;
            }
            for start in 0..=row.len() - want.len() {
                if !want.iter().zip(&row[start..]).all(|(a, (_, b))| a == b) {
                    continue;
                }
                let r = Rect::new(row[start].0, y, w, 1);
                let at = Position::new(r.x, r.y);
                let covered = app.tips.iter().any(|(t, _)| t.contains(at));
                let behind_modal = app
                    .hits
                    .iter()
                    .rev()
                    .find(|(h, _)| h.contains(at))
                    .is_some_and(|(_, h)| matches!(h, Hit::Dismiss));
                if !covered && !behind_modal {
                    app.tips.push((r, Tip::new(full.clone())));
                }
            }
        }
    }
}

/// The tooltip of whatever the mouse rests on, once it has rested long enough.
/// Drawn last, over everything.
fn draw_tooltip(f: &mut Frame, app: &App) {
    let Some(at) = app.hover else { return };
    if app.tip_hidden || app.now_ms.saturating_sub(app.hover_ms) < crate::tooltip::DELAY_MS {
        return;
    }
    let Some((_, tip)) = app.tips.iter().rev().find(|(r, _)| r.contains(at)) else {
        return;
    };
    let t = Tooltip::new(tip);
    let r = t.area(at, f.area());
    f.render_widget(t, r);
}

/// Drops the tooltips under `r`: something was drawn over them.
pub(crate) fn occlude(app: &mut App, r: Rect) {
    app.tips.retain(|(t, _)| !t.intersects(r));
}

/// Registers a tooltip for `r` when there is one.
pub(crate) fn tip(app: &mut App, r: Rect, t: Option<Tip>) {
    if let Some(t) = t
        && !r.is_empty()
    {
        app.tips.push((r, t));
    }
}

/// Highlights whatever a click would act on under the mouse (bold, green text),
/// so it's clear the UI takes the mouse. The runtime also turns the pointer
/// into a hand, or a resize arrow over a divider (hovered or dragged).
fn draw_hover(f: &mut Frame, app: &mut App) {
    hover_panel(f, app);
    let hit = app.hover.and_then(|p| {
        app.hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(p))
            .filter(|(_, h)| h.clickable())
            .map(|(r, h)| (*r, *h))
    });
    let divider = match (app.dragging, hit) {
        (Some(id), _) => {
            let s = app.panes.get(id);
            s.dragging().and_then(|p| s.divider(p)).map(|r| (r, id))
        }
        (None, Some((r, Hit::Divider(id, _)))) => Some((r, id)),
        _ => None,
    };
    if let Some((r, id)) = divider {
        crate::split::paint_divider(f.buffer_mut(), r, BOTTLE);
        app.pointer = match app.panes.get(id).dir() {
            ratatui::layout::Direction::Horizontal => Pointer::ColResize,
            ratatui::layout::Direction::Vertical => Pointer::RowResize,
        };
        return;
    }
    app.pointer = if hit.is_some() {
        Pointer::Hand
    } else {
        Pointer::Default
    };
    let Some((r, _)) = hit else { return };
    let buf = f.buffer_mut();
    for y in r.top()..r.bottom() {
        for x in r.left()..r.right() {
            if let Some(c) = buf.cell_mut((x, y)) {
                c.modifier.insert(Modifier::BOLD);
                // On a filled cell (the selected row) green text would vanish.
                if c.bg == ratatui::style::Color::Reset {
                    c.fg = SAGE;
                }
            }
        }
    }
}

/// Lights up the border of the panel under the mouse (SAGE, softer than the
/// BOTTLE of focused modals). Only plain border cells change, not titles.
fn hover_panel(f: &mut Frame, app: &App) {
    if app.modal.is_some() || app.dragging.is_some() {
        return;
    }
    let Some(p) = app.hover else { return };
    let Some(r) = app.panels.iter().rev().find(|r| r.contains(p)).copied() else {
        return;
    };
    let buf = f.buffer_mut();
    let edge = |x: u16, y: u16| x == r.left() || x + 1 == r.right() || y == r.top() || y + 1 == r.bottom();
    for y in r.top()..r.bottom() {
        for x in r.left()..r.right() {
            if !edge(x, y) {
                continue;
            }
            if let Some(c) = buf.cell_mut((x, y))
                && c.fg == LINE
                && "─│╭╮╰╯".contains(c.symbol())
            {
                c.fg = SAGE;
            }
        }
    }
}

// ---- building blocks -------------------------------------------------

pub(crate) fn panel<'a>(title_spans: Vec<Span<'a>>, focus: bool) -> Block<'a> {
    let mut t = vec![Span::raw(" ")];
    t.extend(title_spans);
    t.push(Span::raw(" "));
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(if focus { fg(BOTTLE) } else { border() })
        .title(Line::from(t))
}

pub(crate) fn put(f: &mut Frame, area: Rect, line: Line) {
    if area.width > 0 && area.height > 0 {
        f.render_widget(Paragraph::new(line), area);
    }
}

pub(crate) fn row(area: Rect, i: u16) -> Rect {
    Rect::new(area.x, area.y + i, area.width, 1).intersection(area)
}

pub(crate) fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    )
}

pub(crate) fn line_width(l: &Line) -> usize {
    l.spans.iter().map(|s| width(&s.content)).sum()
}

/// A thin scrollbar on a border column: `│` track, `┃` thumb.
pub(crate) fn scrollbar(f: &mut Frame, track: Rect, offset: usize, view: usize, len: usize) {
    if len <= view || track.height == 0 {
        return;
    }
    let h = track.height as usize;
    let thumb = ((h * view) / len).clamp(1, h);
    let max_off = len - view;
    let start = ((h - thumb) * offset.min(max_off) + max_off / 2) / max_off.max(1);
    let buf = f.buffer_mut();
    for i in 0..h {
        let (sym, style) = if i >= start && i < start + thumb {
            ("┃", fg(BOTTLE))
        } else {
            ("│", border())
        };
        if let Some(cell) = buf.cell_mut(Position::new(track.x, track.y + i as u16)) {
            cell.set_symbol(sym).set_style(style);
        }
    }
}

pub(crate) fn dim_backdrop(f: &mut Frame, area: Rect) {
    f.buffer_mut()
        .set_style(area, Style::new().add_modifier(Modifier::DIM));
}

pub(crate) fn kv<'a>(label: &'a str, value: Vec<Span<'a>>) -> Line<'a> {
    let mut s = vec![Span::styled(format!("{label:<8}"), muted())];
    s.extend(value);
    Line::from(s)
}

// ---- header ------------------------------------------------------------

fn draw_header(f: &mut Frame, app: &mut App, area: Rect, tabs: bool) {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(border())
        .title(Line::from(
            [
                vec![Span::raw(" ")],
                crate::theme::wordmark(),
                vec![Span::raw(" ")],
            ]
            .concat(),
        ));
    let inner = block.inner(area).inner(Margin::new(1, 0));
    f.render_widget(block, area);
    if tabs {
        draw_tabs(
            f,
            app,
            Rect::new(area.x + 12, area.y, area.width.saturating_sub(14), 1),
        );
    }

    let Some(repo) = app.repo().cloned() else {
        put(
            f,
            row(inner, 0),
            Line::from(Span::styled("no repository", muted())),
        );
        return;
    };
    let data = app.current().cloned();

    // Row 1: repo and clone counts.
    let right = match &data {
        Some(d) => {
            let busy = app.running().filter(|j| j.repo == repo.root).count();
            let mut s = format!(
                "{} clone{} · {} mounted",
                d.status.clones,
                if d.status.clones == 1 { "" } else { "s" },
                d.status.mounted
            );
            if busy > 0 {
                s = format!("{busy} running · {s}");
            }
            s
        }
        None => String::new(),
    };
    let rw = width(&right) as u16;
    let left_w = inner.width.saturating_sub(rw + 2) as usize;
    let root = fmt::tilde(&repo.root);
    let (name, name_tip) = cut(&repo.name, left_w);
    let (path, path_tip) = cut_left(&root, left_w.saturating_sub(width(&name) + 2));
    let mut tips = SpanTips::default();
    tips.add(0, 0, name_tip);
    tips.add(0, 2, path_tip);
    let line = Line::from(vec![
        Span::styled(name, bold()),
        Span::raw("  "),
        Span::styled(path, muted()),
    ]);
    tips.place(std::slice::from_ref(&line), row(inner, 0), 0, &mut app.tips);
    put(f, row(inner, 0), line);
    if rw > 0 && inner.width > rw {
        put(
            f,
            Rect::new(inner.right() - rw, inner.y, rw, 1),
            Line::from(Span::styled(right, muted())),
        );
    }

    // Row 2: the golden image.
    let (line, tips) = golden_line(app, data.as_ref(), inner.width as usize);
    tips.place(std::slice::from_ref(&line), row(inner, 1), 0, &mut app.tips);
    put(f, row(inner, 1), line);
}

/// The header's golden-image line, with tooltips for its terse parts.
fn golden_line<'a>(app: &App, data: Option<&RepoData>, w: usize) -> (Line<'a>, SpanTips) {
    let mut tips = SpanTips::default();
    let label = Span::styled("golden  ", muted());
    if let Some(j) = app.golden_job() {
        let step = j
            .current_step()
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "starting".into());
        let verb = if matches!(j.task, Task::Init) {
            "building"
        } else {
            "refreshing"
        };
        let (step, step_tip) = cut(&step, w.saturating_sub(45).max(8));
        tips.add(0, 2, step_tip.map(|t| t.note("l to watch")));
        let line = Line::from(vec![
            label,
            Span::styled(format!("{} ", spinner(app.now_ms)), fg(BOTTLE)),
            Span::styled(format!("{verb} · {step}"), bold()),
            Span::styled(
                format!(" · {} · l to watch", fmt::secs(j.elapsed_ms(app.now_ms) as f64)),
                muted(),
            ),
        ]);
        return (line, tips);
    }
    if let Some(e) = app.current_error() {
        let (shown, t) = cut(&format!("✗ {e}"), w.saturating_sub(8));
        tips.add(0, 1, t);
        return (Line::from(vec![label, Span::styled(shown, fg(RED))]), tips);
    }
    let Some(d) = data else {
        let line = Line::from(vec![
            label,
            Span::styled(format!("{} loading", spinner(app.now_ms)), muted()),
        ]);
        return (line, tips);
    };
    let Some(g) = &d.status.golden else {
        let line = Line::from(vec![
            label,
            Span::styled("○ not built yet", fg(AMBER)),
            Span::styled(" · press ", muted()),
            Span::styled("i", key()),
            Span::styled(" to build it", muted()),
        ]);
        tips.add(
            0,
            1,
            Some(Tip::new(
                "No golden image: the checkout with deps warmed that every clone copies.",
            )),
        );
        return (line, tips);
    };
    let sep = || Span::styled(" · ", muted());
    let mut spans = vec![
        label,
        Span::styled("● ", fg(SAGE)),
        Span::styled(format!("gen {}", g.meta.generation), bold()),
        sep(),
        Span::styled(fmt::short_commit(&g.meta.commit), fg(PLUM)),
        sep(),
        Span::raw(format!("{} old", fmt::age(g.age_secs))),
        sep(),
    ];
    tips.add(
        0,
        2,
        Some(Tip::new(format!(
            "Golden image generation {}: new clones copy it.",
            g.meta.generation
        ))),
    );
    tips.add(
        0,
        4,
        Some(Tip::new(g.meta.commit.clone()).note(format!("the {} commit it was built from", g.meta.base))),
    );
    // Long form when it fits, else drop the base name.
    let long = w >= 70 + g.meta.base.len();
    let base = if long {
        format!(" {}", g.meta.base)
    } else {
        String::new()
    };
    let behind_tip = match g.behind {
        Some(0) => Tip::new(format!("Up to date with {}.", g.meta.base)),
        Some(n) => Tip::new(format!(
            "{} has {n} commit{} the golden image lacks.",
            g.meta.base,
            if n == 1 { "" } else { "s" }
        ))
        .note("r refreshes it"),
        None => Tip::new(format!("Unknown: {} could not be compared.", g.meta.base)),
    };
    tips.add(0, spans.len(), Some(behind_tip));
    match g.behind {
        Some(0) if long => spans.push(Span::styled(format!("✓ up to date with{base}"), fg(SAGE))),
        Some(0) => spans.push(Span::styled("✓ current", fg(SAGE))),
        Some(n) => spans.push(Span::styled(format!("↓{n} behind{base}"), fg(AMBER))),
        None => spans.push(Span::styled("? behind", muted())),
    }
    spans.push(sep());
    tips.add(
        0,
        spans.len(),
        Some(Tip::new(
            "Size of the golden image on disk; clones share its blocks.",
        )),
    );
    spans.push(Span::raw(fmt::bytes(g.image_bytes)));
    if g.meta.dirty {
        spans.push(sep());
        tips.add(
            0,
            spans.len(),
            Some(Tip::new(
                "Warm steps left tracked files modified; clones inherit the changes.",
            )),
        );
        spans.push(Span::styled("dirty warm", fg(AMBER)));
    }
    (Line::from(spans), tips)
}

fn draw_tabs(f: &mut Frame, app: &mut App, area: Rect) {
    if app.repos.len() < 2 || area.width < 8 {
        return;
    }
    let labels: Vec<String> = app
        .repos
        .iter()
        .map(|r| format!(" {} ", trunc(&r.name, 18)))
        .collect();
    let total: usize = labels.iter().map(|l| width(l) + 1).sum::<usize>() + 1;
    if total as u16 <= area.width {
        let mut x = area.right() - total as u16;
        put(
            f,
            Rect::new(x, area.y, 1, 1),
            Line::from(Span::styled(" ", border())),
        );
        x += 1;
        for (i, l) in labels.iter().enumerate() {
            let w = width(l) as u16;
            let style = if i == app.repo_idx { selected() } else { muted() };
            let r = Rect::new(x, area.y, w, 1);
            put(f, r, Line::from(Span::styled(l.clone(), style)));
            app.hits.push((r, Hit::Repo(i)));
            let name = &app.repos[i].name;
            let t = (width(name) > 18).then(|| Tip::new(name.clone()));
            tip(app, r, t);
            put(f, Rect::new(x + w, area.y, 1, 1), Line::from(" "));
            x += w + 1;
        }
    } else {
        // Too many to show: ‹ current n/m ›
        let cur = &labels[app.repo_idx];
        let s = format!(" ‹{cur}{}/{}› ", app.repo_idx + 1, app.repos.len());
        let w = width(&s) as u16;
        if w <= area.width {
            let r = Rect::new(area.right() - w, area.y, w, 1);
            put(f, r, Line::from(Span::styled(s, fg(BOTTLE))));
            app.hits.push((r, Hit::Key(KeyCode::Tab, KeyModifiers::NONE)));
        }
    }
}

// ---- sidebar -----------------------------------------------------------

pub const SIDEBAR_MIN_WIDTH: u16 = 100;

/// Every repo with its clone count and golden state, then the global tools.
fn draw_sidebar(f: &mut Frame, app: &mut App, area: Rect) {
    let block = panel(vec![Span::styled("repos", title())], false);
    let inner = block.inner(area).inner(Margin::new(1, 0));
    f.render_widget(block, area);
    if inner.height < 4 {
        return;
    }
    let tools: Vec<(char, &str, Line)> = {
        let prunable = app.current().map_or(0, |d| d.summary.prunable);
        let svc = match app.service {
            Some(true) => Span::styled("● on", fg(SAGE)),
            Some(false) => Span::styled("○ off", muted()),
            None => Span::styled("", muted()),
        };
        vec![
            ('s', "settings", Line::from("")),
            (
                'g',
                "cleanup",
                Line::from(if prunable > 0 {
                    Span::styled(format!("{prunable} merged"), fg(SAGE))
                } else {
                    Span::raw("")
                }),
            ),
            ('D', "doctor", Line::from("")),
            ('S', "service", Line::from(svc)),
        ]
    };
    let tools_h = tools.len() as u16 + 1;
    // One row under the repos for "+ add repo".
    let list_h = inner.height.saturating_sub(tools_h + 1);
    let w = inner.width as usize;
    let repos = app.repos.clone();
    for (i, r) in repos.iter().enumerate().take(list_h as usize) {
        let rr = row(inner, i as u16);
        let current = i == app.repo_idx;
        let busy = app.running().any(|j| j.repo == r.root);
        let (state, state_style) = match &r.summary {
            _ if busy => (spinner(app.now_ms).to_string(), fg(BOTTLE)),
            None => (String::new(), muted()),
            Some(s) if s.generation.is_none() => ("set up".into(), fg(AMBER)),
            Some(s) if s.refreshing => (format!("{} {}", spinner(app.now_ms), s.clones), fg(BOTTLE)),
            Some(s) if s.stale => (format!("{} ●", s.clones), fg(AMBER)),
            Some(s) => (format!("{} ●", s.clones), fg(SAGE)),
        };
        let state_tip = match &r.summary {
            _ if busy => Some(Tip::new("An operation is running in this repo.")),
            None => None,
            Some(s) if s.generation.is_none() => Some(Tip::new("No golden image yet: i builds it.")),
            Some(s) => {
                let clones = format!("{} clone{}", s.clones, if s.clones == 1 { "" } else { "s" });
                Some(Tip::new(if s.refreshing {
                    format!("{clones} · golden image refreshing")
                } else if s.stale {
                    format!("{clones} · golden image stale: r refreshes it")
                } else {
                    format!("{clones} · golden image fresh")
                }))
            }
        };
        let sw = width(&state);
        let name_w = w.saturating_sub(sw + 3);
        let (name, name_tip) = cut(&r.name, name_w);
        let name_tip = name_tip.map(|t| t.note(fmt::tilde(&r.root)));
        tip(
            app,
            Rect::new(rr.x + 2, rr.y, width(&name) as u16, 1).intersection(rr),
            name_tip,
        );
        tip(
            app,
            Rect::new(rr.x + 3 + name_w as u16, rr.y, sw as u16, 1).intersection(rr),
            state_tip,
        );
        let mut spans = vec![
            Span::styled(if current { "▌" } else { " " }, fg(BOTTLE)),
            Span::raw(" "),
            Span::styled(pad(&name, name_w), if current { bold() } else { Style::new() }),
            Span::raw(" "),
        ];
        // The count stays plain; only the dot carries the state colour.
        match state.rsplit_once(' ') {
            Some((n, dot)) if dot == "●" => {
                spans.push(Span::styled(format!("{n} "), muted()));
                spans.push(Span::styled(dot.to_string(), state_style));
            }
            _ => spans.push(Span::styled(state, state_style)),
        }
        put(f, rr, Line::from(spans));
        if current {
            f.buffer_mut()
                .set_style(rr, Style::new().add_modifier(Modifier::BOLD));
        }
        app.hits.push((rr, Hit::Repo(i)));
    }
    if repos.len() > list_h as usize {
        put(
            f,
            row(inner, list_h.saturating_sub(1)),
            Line::from(Span::styled(
                format!("  +{} more · tab", repos.len() - list_h as usize + 1),
                muted(),
            )),
        );
    }
    let add = row(inner, (repos.len() as u16).min(list_h));
    put(
        f,
        add,
        Line::from(vec![Span::styled("+ ", key()), Span::styled("add repo", muted())]),
    );
    app.hits.push((add, key_hit('A')));
    let top = inner.y + inner.height - tools.len() as u16;
    put(
        f,
        Rect::new(inner.x, top - 1, inner.width, 1),
        Line::from(Span::styled("─".repeat(w), border())),
    );
    for (i, (k, label, right)) in tools.into_iter().enumerate() {
        let r = Rect::new(inner.x, top + i as u16, inner.width, 1);
        put(
            f,
            r,
            Line::from(vec![
                Span::styled(format!("{k} "), key()),
                Span::styled(label.to_string(), muted()),
            ]),
        );
        let rw = line_width(&right) as u16;
        if rw > 0 && rw < inner.width {
            let rr = Rect::new(inner.right() - rw, r.y, rw, 1);
            put(f, rr, right);
            let t = match (k, app.service) {
                ('g', _) => Some(Tip::new("Clones whose PR is merged: cleanup removes them.")),
                ('S', Some(true)) => Some(Tip::new(
                    "Background service on: refreshes stale images when you pull, remounts clones at login.",
                )),
                ('S', Some(false)) => {
                    Some(Tip::new("Background service off.").note("s, then S, turns it on"))
                }
                _ => None,
            };
            tip(app, rr, t);
        }
        // The service row opens settings, where S toggles it with context.
        let k = if k == 'S' { 's' } else { k };
        app.hits.push((r, key_hit(k)));
    }
}

// ---- body --------------------------------------------------------------

/// Sidebar | clone list | detail, through the resizable splits in
/// `app.panes`. Returns the area right of the sidebar and the list's rect.
fn draw_body(f: &mut Frame, app: &mut App, area: Rect, sidebar: bool) -> (Rect, Rect) {
    use crate::panes::{DETAIL, SIDEBAR, SIDEBAR_WIDTH, STACK_DETAIL, SplitId};
    // Where the detail goes depends on default widths, so resizing a panel
    // never flips it between the side and the bottom.
    let main_w = area.width.saturating_sub(if sidebar { SIDEBAR_WIDTH } else { 0 });
    let right = main_w >= 110;
    let stacked = !right && area.height >= 26;
    let body = &mut app.panes.body;
    body.show(SIDEBAR, sidebar);
    body.show(DETAIL, right);
    let rects = body.layout(area);
    let mut dividers: Vec<(Rect, Hit)> = body
        .dividers()
        .iter()
        .map(|&(p, r)| (r, Hit::Divider(SplitId::Body, p)))
        .collect();
    let main = rects[1];
    let (list, detail) = if right {
        (main, Some(rects[DETAIL]))
    } else if stacked {
        let r = app.panes.stack.layout(main);
        dividers.extend(
            app.panes
                .stack
                .dividers()
                .iter()
                .map(|&(p, r)| (r, Hit::Divider(SplitId::Stack, p))),
        );
        (r[0], Some(r[STACK_DETAIL]))
    } else {
        (main, None)
    };
    if sidebar {
        draw_sidebar(f, app, rects[SIDEBAR]);
    }
    // Plain git worktrees get their own panel under the clones when there
    // is room for both; on short terminals they stay in the clone list.
    let wts = !app.visible_worktrees().is_empty() && list.height >= 14;
    if wts {
        let s = &mut app.panes.worktrees;
        let r = s.layout(list);
        dividers.extend(
            s.dividers()
                .iter()
                .map(|&(p, r)| (r, Hit::Divider(SplitId::Worktrees, p))),
        );
        draw_list(f, app, r[0], false);
        draw_worktrees(f, app, r[crate::panes::WORKTREES]);
    } else {
        draw_list(f, app, list, true);
    }
    if let Some(d) = detail {
        draw_detail(f, app, d);
        app.panels.push(d);
    }
    if sidebar {
        app.panels.push(rects[SIDEBAR]);
    }
    app.hits.extend(dividers);
    let main = if sidebar {
        Rect::new(main.x, area.y, area.right() - main.x, area.height)
    } else {
        area
    };
    (main, list)
}

pub(crate) fn empty_state(f: &mut Frame, area: Rect, mut lines: Vec<Line>) {
    // A lone ◆ heading becomes the full mark when there is room for it.
    let mark = crate::theme::mark_lines();
    if lines.first().is_some_and(|l| l.to_string() == "◆") && (lines.len() + mark.len()) as u16 <= area.height
    {
        lines.splice(0..1, mark.into_iter().chain([Line::from("")]));
    }
    let h = lines.len() as u16;
    let y = area.y + area.height.saturating_sub(h) / 2;
    f.render_widget(
        Paragraph::new(lines).centered(),
        Rect::new(area.x, y, area.width, h.min(area.height)),
    );
}

/// The clone list. With `inline_wts`, plain worktrees follow the clones under
/// a heading; otherwise `draw_worktrees` shows them in their own panel.
fn draw_list(f: &mut Frame, app: &mut App, area: Rect, inline_wts: bool) {
    let total = app.current().map(|d| d.clones.len()).unwrap_or(0);
    let total_wt = if inline_wts {
        app.current().map(|d| d.worktrees.len()).unwrap_or(0)
    } else {
        0
    };
    let vis_len = app.visible().len();
    let mut t = vec![Span::styled("clones", title())];
    if app.current().is_some() {
        let count = if app.filter.is_empty() {
            format!(" {total}")
        } else {
            format!(" {vis_len}/{total}")
        };
        t.push(Span::styled(count, muted()));
        if total_wt > 0 {
            t.push(Span::styled(
                format!(
                    " · {total_wt} git worktree{}",
                    if total_wt == 1 { "" } else { "s" }
                ),
                muted(),
            ));
        }
    }
    if !app.marks.is_empty() {
        t.push(Span::styled(format!(" · {} marked", app.marks.len()), fg(AMBER)));
    }
    if app.filtering || !app.filter.is_empty() {
        t.push(Span::styled("  /", key()));
        t.push(Span::styled(app.filter.clone(), bold()));
        if app.filtering {
            t.push(Span::styled("▏", fg(BOTTLE)));
        }
    }
    let block = panel(t, false);
    let inner = block.inner(area).inner(Margin::new(1, 0));
    f.render_widget(block, area);
    app.panels.push(area);
    app.hits.push((inner, Hit::ScrollList));

    if app.repo().is_none() {
        let mut lines = vec![
            Line::from(Span::styled("◆", fg(BOTTLE))),
            Line::from(Span::styled("no repos yet", bold())),
            Line::from(""),
            Line::from(vec![
                Span::styled("A", key()),
                Span::styled(
                    " adds one: pick a git repo, see what clove will do, build it",
                    muted(),
                ),
            ]),
        ];
        if let Some(n) = &app.notice {
            for l in fmt::wrap(n, inner.width.saturating_sub(4) as usize) {
                lines.push(Line::from(Span::styled(l, muted())));
            }
        }
        empty_state(f, inner, lines);
        return;
    }
    if let (Some(e), None) = (app.current_error(), app.current()) {
        let mut lines = vec![Line::from(Span::styled("✗ could not read this repo", fg(RED)))];
        for l in fmt::wrap(e, inner.width.saturating_sub(4) as usize) {
            lines.push(Line::from(Span::styled(l, muted())));
        }
        empty_state(f, inner, lines);
        return;
    }
    let Some(data) = app.current().cloned() else {
        empty_state(
            f,
            inner,
            vec![Line::from(Span::styled(
                format!("{} loading", spinner(app.now_ms)),
                muted(),
            ))],
        );
        return;
    };
    if data.status.golden.is_none() && total == 0 {
        let building = app.golden_job().is_some();
        let mut lines = vec![
            Line::from(Span::styled("◆", fg(BOTTLE))),
            Line::from(Span::styled(
                format!("{} has no golden image yet", data.status.name),
                bold(),
            )),
            Line::from(""),
        ];
        if building {
            lines.push(Line::from(vec![
                Span::styled(format!("{} ", spinner(app.now_ms)), fg(BOTTLE)),
                Span::styled("building it now · ", muted()),
                Span::styled("l", key()),
                Span::styled(" to watch", muted()),
            ]));
        } else {
            lines.push(Line::from(vec![
                Span::styled("press ", muted()),
                Span::styled("i", key()),
                Span::styled(" to build it: a checkout of ", muted()),
                Span::raw(data.status.base.clone()),
                Span::styled(" with deps warmed", muted()),
            ]));
            lines.push(Line::from(Span::styled(
                "slow once, then every new clone takes about a second",
                muted(),
            )));
        }
        empty_state(f, inner, lines);
        return;
    }
    if total == 0 && total_wt == 0 {
        empty_state(
            f,
            inner,
            vec![
                Line::from(Span::styled("◆", fg(BOTTLE))),
                Line::from(Span::styled("no clones yet", bold())),
                Line::from(""),
                Line::from(vec![
                    Span::styled("n", key()),
                    Span::styled(" makes one in about a second, deps and dev env included", muted()),
                ]),
            ],
        );
        return;
    }
    let clones: Vec<CloneInfo> = app.visible().into_iter().cloned().collect();
    let all_wts: Vec<OtherWorktree> = app.visible_worktrees().into_iter().cloned().collect();
    let tree = tree_marks(app);
    // Columns line up across both panels.
    let cols = columns(&clones, &all_wts, &tree, inner.width as usize);
    let wts = if inline_wts { all_wts } else { vec![] };
    if !inline_wts && clones.is_empty() {
        let msg = if app.filter.is_empty() {
            vec![
                Span::styled("no clones yet · ", muted()),
                Span::styled("n", key()),
                Span::styled(" makes one · ", muted()),
                Span::styled("c", key()),
                Span::styled(" turns a worktree below into one", muted()),
            ]
        } else {
            vec![
                Span::styled("no clone matches ", muted()),
                Span::styled(format!("/{}", app.filter), bold()),
            ]
        };
        empty_state(f, inner, vec![Line::from(msg)]);
        return;
    }
    if clones.is_empty() && wts.is_empty() {
        empty_state(
            f,
            inner,
            vec![Line::from(vec![
                Span::styled("no clone matches ", muted()),
                Span::styled(format!("/{}", app.filter), bold()),
            ])],
        );
        return;
    }
    draw_table(f, app, area, inner, &clones, &wts, &tree, cols);
}

/// Where a clone sits in the fork tree: connectors before its name, and
/// `+N forks` after a folded parent's.
struct TreeMark {
    gutter: String,
    note: Option<String>,
}

impl TreeMark {
    fn note_text(&self) -> String {
        self.note.as_ref().map(|n| format!(" {n}")).unwrap_or_default()
    }
}

/// One per listed clone, or none when no clone here has a fork: the list
/// then looks as it always did.
fn tree_marks(app: &App) -> Vec<TreeMark> {
    if !app.has_forks() {
        return vec![];
    }
    app.tree()
        .iter()
        .map(|r| TreeMark {
            gutter: r.gutter(),
            note: crate::lineage::folded_note(r),
        })
        .collect()
}

/// A clone's name cell in the tree: (gutter, name, note) cut to `w` columns
/// together; the note goes first when they don't fit.
fn tree_name(m: &TreeMark, name: &str, w: usize) -> (String, String, String) {
    let gw = width(&m.gutter);
    let mut note = m.note_text();
    if gw + width(name) + width(&note) > w && gw + 4 + width(&note) > w {
        note.clear();
    }
    let room = w.saturating_sub(gw + width(&note));
    (m.gutter.clone(), trunc(name, room), note)
}

/// Plain git worktrees in their own panel under the clones. Selection runs on
/// from the last clone, so the same keys act on both.
fn draw_worktrees(f: &mut Frame, app: &mut App, area: Rect) {
    let clones: Vec<CloneInfo> = app.visible().into_iter().cloned().collect();
    let wts: Vec<OtherWorktree> = app.visible_worktrees().into_iter().cloned().collect();
    let tree = tree_marks(app);
    let total = app.current().map(|d| d.worktrees.len()).unwrap_or(0);
    let count = if app.filter.is_empty() {
        format!(" {total}")
    } else {
        format!(" {}/{total}", wts.len())
    };
    let block = panel(
        vec![
            Span::styled("git worktrees", title()),
            Span::styled(count, muted()),
            Span::styled(" · not clones, ", muted()),
            Span::styled("c", key()),
            Span::styled(" makes one a clone", muted()),
        ],
        false,
    );
    let inner = block.inner(area).inner(Margin::new(1, 0));
    f.render_widget(block, area);
    app.panels.push(area);
    app.hits.push((inner, Hit::ScrollList));
    let cols = columns(&clones, &wts, &tree, inner.width as usize);
    let mut head = format!(
        "  {}  {}  {}",
        pad("NAME", cols.name),
        pad("BRANCH", cols.branch),
        pad("STATE", cols.changes)
    );
    if cols.path > 0 {
        head.push_str(&" ".repeat(cols.age + cols.size + 4));
        head.push_str("  PATH");
    }
    put(
        f,
        row(inner, 0),
        Line::from(Span::styled(head, muted().add_modifier(Modifier::BOLD))),
    );
    let h = inner.height.saturating_sub(1) as usize;
    let n = clones.len();
    let len = wts.len();
    if let Some(sel) = app.selected.checked_sub(n).filter(|s| *s < len) {
        app.wt_scroll.follow(sel, h, len);
    }
    app.wt_scroll.clamp(h, len);
    let off = app.wt_scroll.offset().min(len.saturating_sub(h));
    for (i, w) in wts.iter().enumerate().skip(off).take(h) {
        let r = row(inner, 1 + (i - off) as u16);
        put(f, r, worktree_row(app, w, &cols));
        worktree_tips(app, w, &cols, r);
        if app.marked(&Mark::Worktree(w.path.clone())) {
            mark_gutter(f, r);
        }
        if n + i == app.selected {
            f.buffer_mut().set_style(r, selected());
        }
        app.hits.push((r, Hit::Row(n + i)));
    }
    let track = Rect::new(area.right() - 1, inner.y + 1, 1, h as u16);
    scrollbar(f, track, off, h, len);
}

struct Cols {
    name: usize,
    branch: usize,
    changes: usize,
    age: usize,
    size: usize,
    path: usize,
}

fn columns(clones: &[CloneInfo], wts: &[OtherWorktree], tree: &[TreeMark], w: usize) -> Cols {
    // The tree's connectors and notes widen the name column, up to a point.
    let extra = |i: usize| {
        tree.get(i)
            .map(|m| width(&m.gutter) + width(&m.note_text()))
            .unwrap_or(0)
    };
    let max_extra = (0..clones.len()).map(extra).max().unwrap_or(0).min(12);
    let name = clones
        .iter()
        .enumerate()
        .map(|(i, c)| width(&c.name) + extra(i))
        .chain(wts.iter().map(|w| width(&w.name)))
        .max()
        .unwrap_or(4)
        .clamp(4, 26 + max_extra);
    let branch = clones
        .iter()
        .map(|c| c.branch.as_deref().map(width).unwrap_or(10))
        .chain(wts.iter().map(|w| w.branch.as_deref().map(width).unwrap_or(10)))
        .max()
        .unwrap_or(6)
        .clamp(6, 30);
    let (changes, age, size) = (11, 4, 6);
    // dot(2) + gaps(2 each between six columns)
    let fixed = 2 + changes + age + size + 2 * 5;
    let mut c = Cols {
        name,
        branch,
        changes,
        age,
        size,
        path: 0,
    };
    let avail = w.saturating_sub(fixed);
    if c.name + c.branch > avail {
        // Shrink both in proportion, keeping each readable.
        let total = c.name + c.branch;
        let name = (avail * c.name / total).max(4);
        c.branch = avail.saturating_sub(name).max(6);
        c.name = name;
    }
    c.path = avail.saturating_sub(c.name + c.branch);
    if c.path < 10 {
        c.path = 0;
    }
    c
}

/// One line of the list: a clone, the worktrees' heading (with a blank line
/// before it), or a plain worktree.
enum ListLine<'a> {
    Clone(usize, &'a CloneInfo),
    Gap,
    Heading,
    Worktree(usize, &'a OtherWorktree),
}

#[allow(clippy::too_many_arguments)]
fn draw_table(
    f: &mut Frame,
    app: &mut App,
    area: Rect,
    inner: Rect,
    clones: &[CloneInfo],
    wts: &[OtherWorktree],
    tree: &[TreeMark],
    cols: Cols,
) {
    let gap = "  ";
    let mut head = format!(
        "  {}{gap}{}{gap}{}{gap}{:>age$}{gap}{:>size$}",
        pad("NAME", cols.name),
        pad("BRANCH", cols.branch),
        pad("CHANGES", cols.changes),
        "AGE",
        "SIZE",
        age = cols.age,
        size = cols.size
    );
    if cols.path > 0 {
        head.push_str(gap);
        head.push_str("PATH");
    }
    put(
        f,
        row(inner, 0),
        Line::from(Span::styled(head, muted().add_modifier(Modifier::BOLD))),
    );

    let mut lines: Vec<ListLine> = clones
        .iter()
        .enumerate()
        .map(|(i, c)| ListLine::Clone(i, c))
        .collect();
    if !wts.is_empty() {
        if !clones.is_empty() {
            lines.push(ListLine::Gap);
        }
        lines.push(ListLine::Heading);
        let n = clones.len();
        lines.extend(wts.iter().enumerate().map(|(i, w)| ListLine::Worktree(n + i, w)));
    }
    let h = inner.height.saturating_sub(1) as usize;
    let len = lines.len();
    app.list_height = h;
    // The selection counts rows; the worktrees sit below a heading.
    let sel_line = lines
        .iter()
        .position(|l| matches!(l, ListLine::Clone(i, _) | ListLine::Worktree(i, _) if *i == app.selected))
        .unwrap_or(0);
    // Keep the heading in view above the first worktree.
    let first_wt = clones.len() == app.selected && sel_line > 0;
    app.list_scroll
        .follow(if first_wt { sel_line - 1 } else { sel_line }, h, len);
    app.list_scroll.follow(sel_line, h, len);
    app.list_scroll.clamp(h, len);
    let off = app.list_scroll.offset().min(len.saturating_sub(h));

    for (li, l) in lines.iter().enumerate().skip(off).take(h) {
        let r = row(inner, 1 + (li - off) as u16);
        let vi = match l {
            ListLine::Gap => continue,
            ListLine::Heading => {
                put(
                    f,
                    r,
                    Line::from(vec![
                        Span::styled("  OTHER GIT WORKTREES", muted().add_modifier(Modifier::BOLD)),
                        Span::styled(
                            trunc(
                                "  not clones · c makes one a clone",
                                r.width.saturating_sub(22) as usize,
                            ),
                            muted(),
                        ),
                    ]),
                );
                continue;
            }
            ListLine::Clone(vi, c) => {
                let m = tree.get(*vi);
                put(f, r, clone_row(app, c, &cols, m));
                row_tips(app, c, &cols, r, m);
                if app.marked(&Mark::Clone(c.name.clone())) {
                    mark_gutter(f, r);
                }
                *vi
            }
            ListLine::Worktree(vi, w) => {
                put(f, r, worktree_row(app, w, &cols));
                worktree_tips(app, w, &cols, r);
                if app.marked(&Mark::Worktree(w.path.clone())) {
                    mark_gutter(f, r);
                }
                *vi
            }
        };
        if vi == app.selected {
            f.buffer_mut().set_style(r, selected());
        }
        app.hits.push((r, Hit::Row(vi)));
    }
    let track = Rect::new(area.right() - 1, inner.y + 1, 1, h as u16);
    scrollbar(f, track, off, h, len);
}

/// A row marked for removal: a check in the padding left of it.
fn mark_gutter(f: &mut Frame, r: Rect) {
    if r.x > 0 {
        f.buffer_mut()
            .set_string(r.x - 1, r.y, "✓", fg(AMBER).add_modifier(Modifier::BOLD));
    }
}

fn clone_row<'a>(app: &App, c: &CloneInfo, cols: &Cols, tree: Option<&TreeMark>) -> Line<'a> {
    let gap = || Span::raw("  ");
    let busy = app.busy(&c.name);
    let dot = match (busy, c.mounted) {
        (Some(_), _) => Span::styled(format!("{} ", spinner(app.now_ms)), fg(BOTTLE)),
        (None, true) if !c.failed_steps.is_empty() => Span::styled(in_use_dot(app, c), fg(AMBER)),
        (None, true) => Span::styled(in_use_dot(app, c), fg(SAGE)),
        (None, false) => Span::styled("○ ", muted()),
    };
    let name_style = if c.mounted { bold() } else { muted() };
    let branch = match &c.branch {
        Some(b) => Span::styled(pad(b, cols.branch), fg(PLUM)),
        None => Span::styled(
            pad(
                &match c.head.as_deref() {
                    Some(h) => format!("detached @{}", &h[..h.len().min(7)]),
                    None => "detached".into(),
                },
                cols.branch,
            ),
            muted(),
        ),
    };
    let mut spans = vec![dot];
    match tree {
        None => spans.push(Span::styled(pad(&c.name, cols.name), name_style)),
        Some(m) => {
            let (gutter, name, note) = tree_name(m, &c.name, cols.name);
            let used = width(&gutter) + width(&name) + width(&note);
            spans.extend([
                Span::styled(gutter, border()),
                Span::styled(name, name_style),
                Span::styled(note, muted()),
                Span::raw(" ".repeat(cols.name.saturating_sub(used))),
            ]);
        }
    }
    spans.extend([gap(), branch, gap()]);
    spans.extend(changes(app, c, cols.changes));
    let age = fmt::age(app.now_unix.saturating_sub(c.created_at));
    spans.push(gap());
    spans.push(Span::styled(format!("{age:>w$}", w = cols.age), muted()));
    spans.push(gap());
    spans.push(Span::raw(format!(
        "{:>w$}",
        fmt::bytes(c.own_bytes),
        w = cols.size
    )));
    if cols.path > 0 {
        spans.push(gap());
        spans.push(Span::styled(trunc_left(&fmt::tilde(&c.path), cols.path), muted()));
    }
    Line::from(spans)
}

/// A mounted clone's dot: ◉ while processes use it.
fn in_use_dot(app: &App, c: &CloneInfo) -> &'static str {
    if app.busy_procs(&c.name).is_some_and(|p| !p.is_empty()) {
        "◉ "
    } else {
        "● "
    }
}

/// Tooltips over a clone row's cells: the full text of cut ones, and what
/// the dot and the CHANGES badges mean.
fn row_tips(app: &mut App, c: &CloneInfo, cols: &Cols, r: Rect, tree: Option<&TreeMark>) {
    let dot = Rect::new(r.x, r.y, 1, 1).intersection(r);
    let mut x = r.x + 2;
    let mut cell = |w: usize| {
        let c = Rect::new(x, r.y, w as u16, 1).intersection(r);
        x = x.saturating_add(w as u16 + 2);
        c
    };
    let name = cell(cols.name);
    let branch = cell(cols.branch);
    let changes = cell(cols.changes);
    let _age = cell(cols.age);
    let size = cell(cols.size);
    let path = cell(cols.path);

    let dot_tip = match (app.busy(&c.name), c.mounted) {
        (Some(j), _) => Tip::new(format!("{}…", j.verb())),
        (None, true) if !c.failed_steps.is_empty() => {
            Tip::new(format!("Mounted; setup {} failed.", c.failed_steps.join(", ")))
        }
        (None, true) => match app.busy_procs(&c.name).map_or(0, |p| p.len()) {
            0 => Tip::new("Mounted."),
            n => Tip::new(format!(
                "Mounted, in use by {n} process{}.",
                if n == 1 { "" } else { "es" }
            ))
            .note("p lists them"),
        },
        (None, false) => Tip::new("Not mounted: m mounts it."),
    };
    tip(app, dot, Some(dot_tip));
    match tree {
        None => tip(app, name, cut(&c.name, cols.name).1),
        Some(m) => {
            let (gutter, shown, note) = tree_name(m, &c.name, cols.name);
            let gw = width(&gutter) as u16;
            let at = Rect::new(name.x + gw, name.y, width(&shown) as u16, 1).intersection(name);
            let t = if !note.is_empty() {
                Some(Tip::new(format!("{}{note}", c.name)).note("→ unfolds them"))
            } else {
                (shown != c.name).then(|| Tip::new(c.name.clone()))
            };
            tip(app, at, t);
        }
    }
    if let Some(b) = &c.branch {
        tip(app, branch, cut(b, cols.branch).1);
    }
    let base = app.current().map(|d| d.status.base.clone()).unwrap_or_default();
    tip(app, changes, changes_tip(app, c, &base));
    tip(
        app,
        size,
        Some(
            Tip::new(format!(
                "{} of its own: what removing it frees.",
                fmt::bytes(c.own_bytes)
            ))
            .note(format!(
                "the rest of its {} is shared with the golden image",
                fmt::bytes(c.image_bytes)
            )),
        ),
    );
    if cols.path > 0 {
        tip(app, path, cut_left(&fmt::tilde(&c.path), cols.path).1);
    }
}

/// What each part of the CHANGES cell says, one per line.
fn changes_tip(app: &App, c: &CloneInfo, base: &str) -> Option<Tip> {
    let mut out: Vec<String> = vec![];
    let pr = app
        .current()
        .and_then(|d| d.prs.get(&c.name))
        .and_then(|m| m.pr.as_ref());
    if let Some(pr) = pr
        && pr.state == clove_core::PrState::Merged
    {
        out.push(format!("merged: PR #{} is merged; g cleans it up", pr.number));
    }
    if app.busy(&c.name).is_some() {
        // The cell says what runs; nothing to add.
    } else if let Some(issue) = &c.issue {
        out.push(format!("{issue}: g finishes removing it"));
    } else if let Some(op) = c.operation {
        out.push(format!(
            "{}: stopped on conflicts; R resolves them with the resolver, or fix and git add them, then U continues, X aborts",
            op.word()
        ));
    } else if c.removing_when_free {
        out.push("removing when free: something still uses it; it goes once nothing does".into());
    } else if !c.mounted {
        out.push("unmounted: m mounts it".into());
    } else {
        match c.dirty {
            Some(true) => out.push("dirty: uncommitted changes".into()),
            Some(false) => out.push("clean: no uncommitted changes".into()),
            None => {}
        }
        if let Some(a) = c.ahead.filter(|a| *a > 0) {
            out.push(format!(
                "↑{a}: commit{} not on {base}",
                if a == 1 { "" } else { "s" }
            ));
        }
        if let Some(b) = c.behind.filter(|b| *b > 0) {
            out.push(format!(
                "↓{b}: commit{} on {base} it lacks",
                if b == 1 { "" } else { "s" }
            ));
        }
    }
    if let Some(pr) = pr
        && pr.state == clove_core::PrState::Open
    {
        out.push(format!("#{}: open PR", pr.number));
    }
    if out.is_empty() {
        return None;
    }
    let mut t = Tip::new(out.join("\n"));
    if let Some(pr) = pr {
        t = t.note(pr.title.clone());
    }
    Some(t)
}

/// Tooltips over a plain worktree's row: what it is, and the full text of cut cells.
fn worktree_tips(app: &mut App, w: &OtherWorktree, cols: &Cols, r: Rect) {
    let dot = Rect::new(r.x, r.y, 1, 1).intersection(r);
    let name = Rect::new(r.x + 2, r.y, cols.name as u16, 1).intersection(r);
    let branch = Rect::new(name.right() + 2, r.y, cols.branch as u16, 1).intersection(r);
    let mut what = Tip::new("A plain git worktree, not a clone: c makes it one.");
    if let Some(b) = &w.blocker {
        what = what.note(b.clone());
    }
    tip(app, dot, Some(what));
    tip(app, name, cut(&w.name, cols.name).1);
    if let Some(b) = &w.branch {
        tip(app, branch, cut(b, cols.branch).1);
    }
    let state = Rect::new(branch.right() + 2, r.y, cols.changes as u16, 1).intersection(r);
    let mut lines: Vec<String> = vec![];
    if let Some(pr) = &w.pr {
        lines.push(format!(
            "PR #{} {}",
            pr.number,
            format!("{:?}", pr.state).to_lowercase()
        ));
    }
    if w.missing {
        lines.push("missing: its folder is gone; git worktree prune forgets it".into());
    }
    if w.locked {
        lines.push(match &w.lock_reason {
            Some(why) => format!("locked: {why}"),
            None => "locked".into(),
        });
    }
    match w.dirty {
        Some(true) => lines.push("dirty: uncommitted changes".into()),
        Some(false) if !w.missing => lines.push("clean: no uncommitted changes".into()),
        _ => {}
    }
    if let Some(n) = w.detached_commits.filter(|n| *n > 0) {
        lines.push(format!("{n} commit(s) on no branch: removing it would lose them"));
    }
    if !lines.is_empty() {
        tip(app, state, Some(Tip::new(lines.join("\n"))));
    }
    if cols.path > 0 {
        let x = r.right().saturating_sub(cols.path as u16);
        let path = Rect::new(x, r.y, cols.path as u16, 1).intersection(r);
        tip(app, path, cut_left(&fmt::tilde(&w.path), cols.path).1);
    }
}

/// A plain git worktree: no size or age (clove didn't make it), dimmer than clones.
fn worktree_row<'a>(app: &App, w: &OtherWorktree, cols: &Cols) -> Line<'a> {
    let gap = || Span::raw("  ");
    let busy = app.busy_worktree(&w.path);
    let dot = match busy {
        Some(_) => Span::styled(format!("{} ", spinner(app.now_ms)), fg(BOTTLE)),
        None => Span::styled("◇ ", muted()),
    };
    let branch = match &w.branch {
        Some(b) => Span::styled(pad(b, cols.branch), fg(PLUM)),
        None => Span::styled(
            pad(
                &match w.head.as_deref() {
                    Some(h) => format!("detached @{}", &h[..h.len().min(7)]),
                    None => "detached".into(),
                },
                cols.branch,
            ),
            muted(),
        ),
    };
    let mut parts: Vec<(String, Style)> = vec![];
    if let Some(j) = busy {
        parts.push((format!("{}…", j.verb()), fg(BOTTLE)));
    } else {
        if w.missing {
            parts.push(("missing".into(), fg(AMBER)));
        }
        if w.locked {
            parts.push(("locked".into(), muted()));
        }
        if w.dirty == Some(true) {
            parts.push(("dirty".into(), fg(AMBER)));
        }
        if w.detached_commits.is_some_and(|n| n > 0) {
            parts.push(("orphans".into(), fg(AMBER)));
        }
        match w.pr.as_ref().map(|p| (&p.state, p.number)) {
            Some((clove_core::PrState::Merged, _)) => parts.insert(0, ("merged".into(), fg(SAGE))),
            Some((clove_core::PrState::Open, n)) => parts.push((format!("#{n}"), muted())),
            _ => {}
        }
        if parts.is_empty() {
            let s = if w.dirty.is_some() { "clean" } else { "·" };
            parts.push((s.into(), muted()));
        }
    }
    let mut spans = vec![
        dot,
        Span::styled(pad(&w.name, cols.name), Style::new()),
        gap(),
        branch,
        gap(),
    ];
    spans.extend(cell_parts(parts, cols.changes));
    spans.push(gap());
    spans.push(Span::raw(" ".repeat(cols.age)));
    spans.push(gap());
    spans.push(Span::raw(" ".repeat(cols.size)));
    if cols.path > 0 {
        spans.push(gap());
        spans.push(Span::styled(trunc_left(&fmt::tilde(&w.path), cols.path), muted()));
    }
    Line::from(spans)
}

/// Joins styled words into a cell `w` wide, cutting what doesn't fit.
fn cell_parts<'a>(parts: Vec<(String, Style)>, w: usize) -> Vec<Span<'a>> {
    let mut out = vec![];
    let mut used = 0;
    for (i, (s, st)) in parts.into_iter().enumerate() {
        let s = if i > 0 { format!(" {s}") } else { s };
        let room = w.saturating_sub(used);
        if room == 0 {
            break;
        }
        let s = trunc(&s, room);
        used += width(&s);
        out.push(Span::styled(s, st));
    }
    out.push(Span::raw(" ".repeat(w.saturating_sub(used))));
    out
}

/// The CHANGES cell, padded to `w`.
fn changes<'a>(app: &App, c: &CloneInfo, w: usize) -> Vec<Span<'a>> {
    let mut parts: Vec<(String, Style)> = vec![];
    if let Some(j) = app.busy(&c.name) {
        parts.push((format!("{}…", j.verb()), fg(BOTTLE)));
    } else {
        for p in c.state() {
            let style = match p {
                StatusPart::Issue(_) | StatusPart::Conflicts(_) | StatusPart::Dirty => fg(AMBER),
                StatusPart::Ahead(_) => fg(SAGE),
                _ => muted(),
            };
            parts.push((p.to_string(), style));
        }
    }
    // The last PR check: a merged clone says so first, an open PR goes last.
    if let Some(pr) = app
        .current()
        .and_then(|d| d.prs.get(&c.name))
        .and_then(|m| m.pr.as_ref())
    {
        match pr.state {
            clove_core::PrState::Merged => parts.insert(0, ("merged".into(), fg(SAGE))),
            clove_core::PrState::Open => parts.push((format!("#{}", pr.number), muted())),
            clove_core::PrState::Closed => {}
        }
    }
    cell_parts(parts, w)
}

/// Appends a TIMINGS header and one bar per step, scaled to the slowest; the
/// slowest bar takes the accent. Returns the step-name column width.
pub(crate) fn timing_lines(
    lines: &mut Vec<Line>,
    tips: &mut SpanTips,
    timings: &[clove_core::Timing],
    w: usize,
) -> usize {
    let total: f64 = timings.iter().map(|t| t.ms).sum();
    let head = "TIMINGS";
    let tot = fmt::secs(total);
    lines.push(Line::from(vec![
        Span::styled(head, muted().add_modifier(Modifier::BOLD)),
        Span::raw(" ".repeat(w.saturating_sub(head.len() + width(&tot)))),
        Span::styled(tot, bold()),
    ]));
    let max = timings.iter().map(|t| t.ms).fold(0.0, f64::max);
    let nw = timings
        .iter()
        .map(|t| width(&t.step))
        .max()
        .unwrap_or(4)
        .clamp(4, 16);
    let vw = 6;
    let bw = w.saturating_sub(nw + vw + 2);
    for t in timings {
        let frac = if max > 0.0 { t.ms / max } else { 0.0 };
        let b = fmt::bar(frac, bw);
        let style = if t.ms == max && timings.len() > 1 {
            fg(BOTTLE)
        } else {
            fg(SAGE)
        };
        let (name, name_tip) = cut(&t.step, nw);
        tips.add(lines.len(), 0, name_tip);
        lines.push(Line::from(vec![
            Span::styled(pad(&name, nw), muted()),
            Span::raw(" "),
            Span::styled(pad(&b, bw), style),
            Span::raw(" "),
            Span::raw(format!("{:>vw$}", fmt::secs(t.ms))),
        ]));
    }
    nw
}

/// With nothing selected, the detail pane describes the golden image.
fn draw_golden_detail(f: &mut Frame, app: &mut App, area: Rect) -> bool {
    let Some(d) = app.current() else {
        return false;
    };
    let Some(g) = d.status.golden.clone() else {
        return false;
    };
    let block = panel(
        vec![Span::styled(format!("golden gen {}", g.meta.generation), title())],
        false,
    );
    let inner = block.inner(area).inner(Margin::new(2, 1));
    f.render_widget(block, area);
    let w = inner.width as usize;
    let vw = w.saturating_sub(8);
    let mut tips = SpanTips::default();
    let (base, base_tip) = cut(&g.meta.base, vw);
    tips.add(0, 1, base_tip);
    tips.add(1, 1, Some(Tip::new(g.meta.commit.clone())));
    let mut lines = vec![
        kv("base", vec![Span::styled(base, fg(PLUM))]),
        kv(
            "commit",
            vec![Span::styled(fmt::short_commit(&g.meta.commit), muted())],
        ),
        kv(
            "built",
            vec![
                Span::raw(format!("{} ago", fmt::age(g.age_secs))),
                Span::styled(" · ", muted()),
                Span::raw(fmt::bytes(g.image_bytes)),
            ],
        ),
    ];
    if !g.meta.steps.is_empty() {
        let (warm, warm_tip) = cut(&g.meta.steps.join(", "), vw);
        tips.add(lines.len(), 1, warm_tip);
        lines.push(kv("warm", vec![Span::raw(warm)]));
    }
    if !g.meta.timings.is_empty() {
        lines.push(Line::from(""));
        timing_lines(&mut lines, &mut tips, &g.meta.timings, w);
    }
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("n", key()),
        Span::styled(" clones it in about a second", muted()),
    ]));
    tips.place(&lines, inner, 0, &mut app.tips);
    f.render_widget(Paragraph::new(lines), inner);
    true
}

fn draw_worktree_detail(f: &mut Frame, app: &App, area: Rect, w: &OtherWorktree) {
    let block = panel(
        vec![
            Span::styled(w.name.clone(), title()),
            Span::styled(" · git worktree", muted()),
        ],
        false,
    );
    let inner = block.inner(area).inner(Margin::new(2, 1));
    f.render_widget(block, area);
    let iw = inner.width as usize;
    let vw = iw.saturating_sub(8);
    let sep = || Span::styled(" · ", muted());
    let mut lines = vec![];
    lines.push(kv(
        "branch",
        match &w.branch {
            Some(b) => vec![Span::styled(trunc(b, vw), fg(PLUM))],
            None => vec![Span::styled("detached", muted())],
        },
    ));
    if let Some(h) = &w.head {
        lines.push(kv("head", vec![Span::styled(fmt::short_commit(h), muted())]));
    }
    let mut status = if let Some(j) = app.busy_worktree(&w.path) {
        vec![Span::styled(
            format!("{} {}", spinner(app.now_ms), j.verb()),
            fg(BOTTLE),
        )]
    } else if w.missing {
        vec![Span::styled("folder is gone", fg(AMBER))]
    } else {
        match w.dirty {
            Some(true) => vec![Span::styled("dirty", fg(AMBER))],
            Some(false) => vec![Span::styled("clean", muted())],
            None => vec![Span::styled("·", muted())],
        }
    };
    if w.locked {
        status.extend([sep(), Span::styled("locked", muted())]);
    }
    if let Some(n) = w.detached_commits.filter(|n| *n > 0) {
        status.extend([
            sep(),
            Span::styled(format!("{n} commits on no branch"), fg(AMBER)),
        ]);
    }
    lines.push(kv("status", status));
    if let Some(r) = &w.lock_reason {
        lines.push(kv("lock", vec![Span::styled(trunc(r, vw), muted())]));
    }
    if let Some(p) = &w.pr {
        let (word, st) = match p.state {
            clove_core::PrState::Merged => ("merged", fg(SAGE)),
            clove_core::PrState::Open => ("open", Style::new()),
            clove_core::PrState::Closed => ("closed", muted()),
        };
        lines.push(kv("pr", vec![Span::styled(format!("#{} {word}", p.number), st)]));
    }
    lines.push(kv("path", vec![Span::raw(trunc_left(&fmt::tilde(&w.path), vw))]));
    lines.push(Line::from(""));
    for l in fmt::wrap(
        "a plain git worktree clove didn't make: no image, no warm deps",
        iw,
    ) {
        lines.push(Line::from(Span::styled(l, muted())));
    }
    lines.push(Line::from(vec![
        Span::styled("c", key()),
        Span::styled(" makes it a clone on its branch · ", muted()),
        Span::styled("d", key()),
        Span::styled(" removes it", muted()),
    ]));
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_detail(f: &mut Frame, app: &mut App, area: Rect) {
    if let Some(w) = app.selected_worktree().cloned() {
        draw_worktree_detail(f, app, area, &w);
        return;
    }
    let Some(c) = app.selected_clone().cloned() else {
        if draw_golden_detail(f, app, area) {
            return;
        }
        let block = panel(vec![Span::styled("details", title())], false);
        let inner = block.inner(area);
        f.render_widget(block, area);
        empty_state(
            f,
            inner,
            vec![Line::from(Span::styled("select a clone", muted()))],
        );
        return;
    };
    // The title sits between the corners and its padding.
    let (name, name_tip) = cut(&c.name, area.width.saturating_sub(6) as usize);
    tip(
        app,
        Rect::new(area.x + 2, area.y, width(&name) as u16, 1).intersection(area),
        name_tip,
    );
    let block = panel(vec![Span::styled(name, title())], false);
    let inner = block.inner(area).inner(Margin::new(2, 1));
    f.render_widget(block, area);
    let w = inner.width as usize;
    let vw = w.saturating_sub(8);
    let sep = || Span::styled(" · ", muted());

    let mut lines = vec![];
    let mut tips = SpanTips::default();
    let mut branch = match &c.branch {
        Some(b) => {
            let (shown, t) = cut(b, vw);
            tips.add(0, 1, t);
            vec![Span::styled(shown, fg(PLUM))]
        }
        None => vec![Span::styled("detached", muted())],
    };
    if c.mounted {
        if let Some(a) = c.ahead.filter(|a| *a > 0) {
            branch.push(Span::styled(format!("  ↑{a}"), fg(SAGE)));
        }
        if let Some(b) = c.behind.filter(|b| *b > 0) {
            branch.push(Span::styled(format!("  ↓{b}"), muted()));
        }
    }
    lines.push(kv("branch", branch));
    if let Some(h) = &c.head {
        tips.add(lines.len(), 1, Some(Tip::new(h.clone())));
        lines.push(kv("head", vec![Span::styled(fmt::short_commit(h), muted())]));
    }
    let mut status = if let Some(j) = app.busy(&c.name) {
        vec![Span::styled(
            format!("{} {}", spinner(app.now_ms), j.verb()),
            fg(BOTTLE),
        )]
    } else if c.mounted {
        let mut s = vec![Span::styled("● mounted", fg(SAGE))];
        match c.dirty {
            Some(true) => s.extend([sep(), Span::styled("dirty", fg(AMBER))]),
            Some(false) => s.extend([sep(), Span::styled("clean", muted())]),
            None => {}
        }
        s
    } else {
        vec![Span::styled("○ unmounted", muted())]
    };
    status.extend([sep(), Span::raw(fmt::bytes(c.own_bytes))]);
    lines.push(kv("status", status));
    let created = fmt::age(app.now_unix.saturating_sub(c.created_at));
    let mut golden = vec![
        Span::raw(format!("gen {}", c.golden_generation)),
        sep(),
        Span::styled(format!("{created} old"), muted()),
    ];
    if let Some(g) = app.current().and_then(|d| d.status.golden.as_ref())
        && g.meta.generation > c.golden_generation
    {
        golden.push(sep());
        tips.add(
            lines.len(),
            golden.len() + 1,
            Some(Tip::new(format!(
                "Made from golden gen {}; new clones start from gen {}.",
                c.golden_generation, g.meta.generation
            ))),
        );
        golden.push(Span::styled(
            format!("golden now {}", g.meta.generation),
            fg(AMBER),
        ));
    }
    lines.push(kv("from", golden));
    // Lineage and checkpoints, only when there are some.
    if let Some(p) = &c.forked_from {
        let (p, t) = cut(p, vw.saturating_sub(5));
        tips.add(lines.len(), 2, t);
        lines.push(kv("forked", vec![Span::styled("from ", muted()), Span::raw(p)]));
    }
    let forks = app.forks_of(&c.name).len();
    if forks > 0 {
        lines.push(kv(
            "forks",
            vec![Span::raw(format!(
                "{forks} fork{}",
                if forks == 1 { "" } else { "s" }
            ))],
        ));
    }
    if c.checkpoints > 0 {
        let n = c.checkpoints;
        lines.push(kv(
            "saved",
            vec![
                Span::raw(format!("{n} checkpoint{}", if n == 1 { "" } else { "s" })),
                sep(),
                Span::styled("b", key()),
                Span::styled(" rewinds", muted()),
            ],
        ));
    }
    let mut procs_key: Option<(usize, usize)> = None;
    if c.mounted
        && let Some(procs) = app.busy_procs(&c.name)
    {
        let helpers = app.procs_of(&c.name).map_or(0, |p| p.len()) - procs.len();
        let mut used = if procs.is_empty() {
            let mut v = vec![Span::styled("none", muted())];
            if helpers > 0 {
                v.extend([
                    sep(),
                    Span::styled(
                        format!("{helpers} helper{}", if helpers == 1 { "" } else { "s" }),
                        muted(),
                    ),
                ]);
            }
            v
        } else {
            // Program names, the first app, and the key that lists them.
            let mut names: Vec<&str> = vec![];
            for p in &procs {
                if !names.contains(&p.label.as_str()) {
                    names.push(&p.label);
                }
            }
            let app_name = procs.iter().find_map(|p| p.app.as_deref());
            let mut text = names.join(", ");
            if let Some(a) = app_name {
                text = format!("{text} in {a}");
            }
            let (shown, t) = cut(&text, vw.saturating_sub(10));
            tips.add(lines.len(), 1, t);
            let style = if c.removing_when_free {
                fg(AMBER)
            } else {
                Style::new()
            };
            vec![Span::styled(shown, style)]
        };
        // "p lists" (or stops), clickable, whenever there is anything to list.
        if procs.len() + helpers > 0 {
            used.push(sep());
            procs_key = Some((lines.len(), used.len() + 1));
            used.push(Span::styled("p", key()));
            let verb = if c.removing_when_free && !procs.is_empty() {
                " stops"
            } else {
                " lists"
            };
            used.push(Span::styled(verb, muted()));
        }
        // A removal waiting for them to exit says so in the label.
        let label = if c.removing_when_free && !procs.is_empty() {
            "held by"
        } else {
            "procs"
        };
        lines.push(kv(label, used));
    }
    // Agent sessions: what the clone is for, how many, and "J lists".
    let mut sessions_key: Option<(usize, usize)> = None;
    if let Some(list) = app.sessions_of(&c.name).filter(|l| !l.is_empty()) {
        let n = list.len();
        let mut v = vec![];
        if let Some(best) = clove_core::sessions::best_title(list) {
            let glyph = clove_core::sessions::source(&best.session.source).map_or("·", |s| s.glyph());
            // Room left after the glyph, " · ● N · J lists".
            let live = if list.iter().any(|l| l.session.live.is_some()) {
                2
            } else {
                0
            };
            let (shown, t) = cut(
                &best.session.title,
                vw.saturating_sub(15 + live + n.to_string().len()),
            );
            tips.add(lines.len(), 1, t);
            v.push(Span::styled(format!("{glyph} {shown}"), fg(PLUM)));
            v.push(sep());
        }
        if list.iter().any(|l| l.session.live.is_some()) {
            v.push(Span::styled("● ", fg(SAGE)));
        }
        v.push(Span::styled(format!("{n}"), muted()));
        v.push(sep());
        sessions_key = Some((lines.len(), v.len() + 1));
        v.push(Span::styled("J", key()));
        v.push(Span::styled(" lists", muted()));
        lines.push(kv("agents", v));
    }
    let (path, path_tip) = cut_left(&fmt::tilde(&c.path), vw);
    tips.add(lines.len(), 1, path_tip);
    lines.push(kv("path", vec![Span::raw(path)]));

    if !c.timings.is_empty() || !c.failed_steps.is_empty() {
        lines.push(Line::from(""));
        let nw = timing_lines(&mut lines, &mut tips, &c.timings, w);
        for s in &c.failed_steps {
            let (step, step_tip) = cut(&format!("setup {s}"), nw);
            tips.add(lines.len(), 1, step_tip);
            lines.push(Line::from(vec![
                Span::styled("✗ ", fg(RED)),
                Span::styled(pad(&step, nw), fg(RED)),
                Span::styled(" failed", fg(RED)),
            ]));
            if let Some(d) = app.current() {
                let log = d.status.state.join("logs").join(format!("{}-{s}.log", c.name));
                let (shown, t) = cut_left(&fmt::tilde(&log), w.saturating_sub(2));
                tips.add(lines.len(), 1, t);
                lines.push(Line::from(vec![Span::raw("  "), Span::styled(shown, muted())]));
            }
        }
    }
    tips.place(&lines, inner, 0, &mut app.tips);
    // "p lists" and "J lists" are buttons: their key and verb spans.
    for (at, c) in [(procs_key, 'p'), (sessions_key, 'J')] {
        if let Some((li, si)) = at
            && let Some(line) = lines.get(li)
            && si + 1 < line.spans.len()
            && li < inner.height as usize
        {
            let x: usize = line.spans[..si].iter().map(|s| width(&s.content)).sum();
            let w = width(&line.spans[si].content) + width(&line.spans[si + 1].content);
            let r = Rect::new(inner.x + x as u16, inner.y + li as u16, w as u16, 1).intersection(inner);
            if !r.is_empty() {
                app.hits.push((r, key_hit(c)));
            }
        }
    }
    f.render_widget(Paragraph::new(lines), inner);
}

// ---- footer ------------------------------------------------------------

pub(crate) type Hint = (&'static str, &'static str, KeyCode);

fn hints(app: &App) -> Vec<Hint> {
    use KeyCode::*;
    match &app.modal {
        Some(Modal::New(_)) => new::hints(),
        Some(Modal::ResolveOffer(_)) => resolve::hints(),
        Some(Modal::Fork(_)) => fork::hints(),
        Some(Modal::Rewind(v)) => rewind::hints(v),
        Some(Modal::Procs(v)) => procs::hints(v),
        Some(Modal::Sessions(_)) => sessions::hints(),
        Some(Modal::Adopt(a)) => adopt::hints(a),
        Some(Modal::Rename(f)) => rename::hints(f),
        Some(Modal::Remove(f)) => remove::hints(f),
        Some(Modal::Job(_)) => job::hints(),
        Some(Modal::Gc(g)) => gc::hints(g),
        Some(Modal::Diff(_)) => crate::diffview::hints(app.diff_prefs),
        Some(Modal::Doctor(_)) => doctor::hints(),
        Some(Modal::Removals(_)) => log::hints(),
        Some(Modal::Stats(_)) => stats::hints(),
        Some(Modal::Settings(sv)) => settings::hints(app, sv),
        Some(Modal::Help) => help::hints(),
        Some(Modal::AddRepo(v)) => crate::add_repo::hints(v),
        None if app.filtering => vec![("⏎", "keep", Enter), ("esc", "clear", Esc), ("↑↓", "move", Down)],
        None => {
            let mut v: Vec<Hint> = vec![];
            if app.current().is_some() && !app.has_golden() {
                v.push(("i", "init", Char('i')));
            } else if !app.marks.is_empty() && app.rows() > 0 {
                v.extend([
                    ("d", "remove marked", Char('d')),
                    ("space", "mark", Char(' ')),
                    ("esc", "unmark all", Esc),
                    ("/", "filter", Char('/')),
                ]);
            } else if app.selected_worktree().is_some() {
                v.extend([
                    ("⏎", "cd", Enter),
                    ("c", "make clone", Char('c')),
                    ("d", "remove", Char('d')),
                    ("n", "new", Char('n')),
                    ("o", "open", Char('o')),
                    ("/", "filter", Char('/')),
                    ("space", "mark", Char(' ')),
                ]);
            } else if let Some(c) = app.selected_clone() {
                v.push(("⏎", "cd", Enter));
                // Early in the bar, so a narrow terminal still shows it.
                if c.mounted {
                    v.push(("v", "changes", Char('v')));
                }
                if app.procs_of(&c.name).is_some_and(|p| !p.is_empty()) {
                    v.push(("p", "processes", Char('p')));
                }
                if app.sessions_of(&c.name).is_some_and(|l| !l.is_empty()) {
                    v.push(("J", "sessions", Char('J')));
                }
                v.extend([("n", "new", Char('n')), ("d", "remove", Char('d'))]);
                v.push(if c.mounted {
                    ("u", "unmount", Char('u'))
                } else {
                    ("m", "mount", Char('m'))
                });
                if c.operation.is_some() {
                    v.extend([
                        ("R", "resolve", Char('R')),
                        ("U", "continue", Char('U')),
                        ("X", "abort", Char('X')),
                    ]);
                } else {
                    v.push(("U", "update", Char('U')));
                }
                if c.checkpoints > 0 {
                    v.push(("b", "rewind", Char('b')));
                }
                if app.tree().get(app.selected).is_some_and(|r| r.forks > 0) {
                    v.push(("←→", "forks", Right));
                }
                v.extend([
                    ("r", "refresh", Char('r')),
                    ("o", "open", Char('o')),
                    ("/", "filter", Char('/')),
                    ("space", "mark", Char(' ')),
                ]);
            } else if app.current().is_some() {
                v.extend([("n", "new", Char('n')), ("r", "refresh", Char('r'))]);
                if !app.filter.is_empty() {
                    v.push(("esc", "clear filter", Esc));
                }
            }
            if app.repos.len() > 1 {
                v.push(("tab", "repo", Tab));
            }
            v.extend([
                ("s", "settings", Char('s')),
                ("g", "cleanup", Char('g')),
                ("L", "log", Char('L')),
                ("t", "timings", Char('t')),
                ("D", "doctor", Char('D')),
                ("A", "add repo", Char('A')),
            ]);
            v
        }
    }
}

fn draw_footer(f: &mut Frame, app: &mut App, area: Rect) {
    // Right: what is running.
    let running: Vec<&Job> = app.running().collect();
    let status = match running.as_slice() {
        [] if app.loading && app.current().is_none() => {
            Line::from(Span::styled(format!("{} loading ", spinner(app.now_ms)), muted()))
        }
        [] => upgrade_badge(app),
        _ if app.quitting => Line::from(vec![
            Span::styled(
                format!("{} finishing before quit · ", spinner(app.now_ms)),
                fg(AMBER),
            ),
            Span::styled("q", key()),
            Span::styled(" now ", muted()),
        ]),
        [j, rest @ ..] => {
            let mut s = vec![
                Span::styled(format!("{} ", spinner(app.now_ms)), fg(BOTTLE)),
                Span::raw(j.title()),
            ];
            if let Some(step) = j.current_step() {
                s.push(Span::styled(format!(" · {}", step.name), muted()));
            }
            if !rest.is_empty() {
                s.push(Span::styled(format!(" +{}", rest.len()), muted()));
            }
            s.push(Span::raw(" "));
            Line::from(s)
        }
    };
    let full = line_width(&status) as u16;
    let sw = full.min(area.width / 2);
    if sw > 0 {
        let r = Rect::new(area.right() - sw, area.y, sw, 1);
        put(f, r, status.clone());
        let badge = running.is_empty() && (app.upgraded_to.is_some() || app.upgrade_available().is_some());
        let t = if badge {
            app.hits
                .push((r, Hit::Key(KeyCode::Char('K'), KeyModifiers::NONE)));
            Some(match &app.upgraded_to {
                Some(v) => Tip::new(format!("clove {v} is installed; this TUI still runs the old one")),
                None => Tip::new("upgrade clove with Homebrew, then restart the service").note("K upgrades"),
            })
        } else if running.is_empty() {
            None
        } else {
            let jobs: Vec<String> = running
                .iter()
                .map(|j| match j.current_step() {
                    Some(s) => format!("{} · {}", j.title(), s.name),
                    None => j.title(),
                })
                .collect();
            Some(Tip::new(jobs.join("\n")).note("l watches the last one"))
        };
        tip(app, r, t);
    }

    let mut list = hints(app);
    let tail: Vec<Hint> = if app.modal.is_none() && !app.filtering {
        vec![
            ("?", "help", KeyCode::Char('?')),
            ("q", "quit", KeyCode::Char('q')),
        ]
    } else {
        vec![]
    };
    let avail = area.width.saturating_sub(sw + 1) as usize;
    let hw = |h: &Hint| width(h.0) + 1 + width(h.1) + 2;
    let tail_w: usize = tail.iter().map(hw).sum();
    let mut used = 1 + tail_w;
    let mut keep = 0;
    for h in &list {
        if used + hw(h) > avail {
            break;
        }
        used += hw(h);
        keep += 1;
    }
    list.truncate(keep);
    list.extend(tail);
    let mut x = area.x + 1;
    for (k, label, code) in list {
        let w = (width(k) + 1 + width(label)) as u16;
        if x + w > area.right() {
            break;
        }
        let r = Rect::new(x, area.y, w, 1);
        put(
            f,
            r,
            Line::from(vec![
                Span::styled(k, key()),
                Span::raw(" "),
                Span::styled(label, muted()),
            ]),
        );
        let mods = if code == KeyCode::BackTab {
            KeyModifiers::SHIFT
        } else {
            KeyModifiers::NONE
        };
        app.hits.push((r, Hit::Key(code, mods)));
        tip(app, r, hint_tip(k, label).map(Tip::new));
        x += w + 2;
    }
}

/// Right of the footer when nothing runs: a newer clove, or one installed
/// that this process isn't running yet.
fn upgrade_badge(app: &App) -> Line<'static> {
    if let Some(v) = &app.upgraded_to {
        return Line::from(Span::styled(
            format!("clove {v} installed · restart to use it "),
            fg(AMBER),
        ));
    }
    match app.upgrade_available() {
        Some(v) => Line::from(vec![
            Span::styled(format!("↑ clove {v} "), fg(BOTTLE)),
            Span::styled("K", key()),
            Span::styled(" upgrade ", muted()),
        ]),
        None => Line::from(""),
    }
}

/// The longer story of a footer hint, where the label is terse.
fn hint_tip(k: &str, label: &str) -> Option<&'static str> {
    Some(match (k, label) {
        ("⏎", "cd") => "cd into the clone and quit (mounts it first)",
        ("n", "new") => "new clone on a branch, from the golden image",
        ("d", "remove") => "remove the clone (asks first)",
        ("m", "mount") => "mount the clone's disk image",
        ("u", "unmount") => "unmount the clone; its files stay in the image",
        ("U", "update") => "bring the clone onto the latest base, then rerun changed setup steps",
        ("U", "continue") => "finish the update once the conflicts are fixed and added",
        ("R", "resolve") => {
            "hand the conflicts to the resolver (update.resolver, claude by default), in this terminal"
        }
        ("X", "abort") => "undo the stopped update: the branch goes back where it was",
        ("b", "rewind") => "put the clone back to one of its checkpoints",
        ("←→", "forks") => "fold or unfold its forks (* all of them)",
        ("r", "refresh") => "refresh the golden image to the latest base",
        ("o", "open") => "open the clone in $EDITOR",
        ("/", "filter") => "filter clones by name or branch",
        ("i", "init") => "build the golden image: a checkout of the base with deps warmed",
        ("tab", "repo") => "next repository (1-9 jumps, [ ] steps)",
        ("s", "settings") => "settings, config files, service, shell integration",
        ("g", "cleanup") => "remove clones whose PR is merged, and leftovers",
        ("D", "doctor") => "check the setup: disk images, git, steps, golden image",
        ("?", "help") => "every key",
        ("end", "follow") => "follow the output as it comes",
        ("x", "reset") => "drop this setting from the chosen file",
        ("←→", "save to") => "which config file edits go to",
        _ => return None,
    })
}

// ---- toasts ------------------------------------------------------------

/// Bottom-right corner of the body, newest at the bottom, older ones stacked
/// above it.
fn draw_toasts(f: &mut Frame, app: &mut App, body: Rect) {
    let mut bottom = body.bottom().saturating_sub(1);
    let maxw = 60.min(body.width.saturating_sub(4)) as usize;
    let toasts: Vec<Toast> = app.toasts.iter().rev().cloned().collect();
    let n = toasts.len();
    for (ri, t) in toasts.into_iter().enumerate() {
        let (icon, color) = match t.kind {
            ToastKind::Ok => ("✓", SAGE),
            ToastKind::Info => ("◆", BOTTLE),
            ToastKind::Warn => ("!", AMBER),
            ToastKind::Err => ("✗", RED),
        };
        let all = fmt::wrap(&t.text, maxw.saturating_sub(6));
        let cut_off = all.len() > 3 || all.iter().any(|l| l.ends_with('…'));
        let lines: Vec<String> = all.into_iter().take(3).collect();
        let tw = lines.iter().map(|l| width(l)).max().unwrap_or(0) + 6;
        let h = lines.len() as u16 + 2;
        if bottom < body.y + h {
            break;
        }
        let r = Rect::new(body.right() - tw as u16 - 2, bottom - h, tw as u16, h);
        f.render_widget(Clear, r);
        occlude(app, r);
        tip(
            app,
            r,
            cut_off.then(|| Tip::new(t.text.clone()).note("click dismisses")),
        );
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(fg(color));
        let inner = block.inner(r).inner(Margin::new(1, 0));
        f.render_widget(block, r);
        let content: Vec<Line> = lines
            .into_iter()
            .enumerate()
            .map(|(i, l)| {
                Line::from(vec![
                    Span::styled(
                        if i == 0 { format!("{icon} ") } else { "  ".into() },
                        fg(color).add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(l),
                ])
            })
            .collect();
        f.render_widget(Paragraph::new(content), inner);
        app.hits.push((r, Hit::Toast(n - 1 - ri)));
        bottom -= h;
    }
}

// ---- modals ------------------------------------------------------------

fn draw_modal(f: &mut Frame, app: &mut App, area: Rect, list: Rect) {
    let Some(modal) = app.modal.clone() else {
        return;
    };
    // Centered modals cover everything but the footer.
    if !matches!(modal, Modal::New(_)) {
        occlude(
            app,
            Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1)),
        );
    }
    match modal {
        Modal::New(form) => new::draw(f, app, list, &form),
        Modal::Help => help::draw(f, app, area),
        Modal::Remove(r) => remove::draw(f, app, area, &r),
        Modal::Adopt(a) => adopt::draw(f, app, area, &a),
        Modal::Rewind(v) => rewind::draw(f, app, area, &v),
        Modal::Procs(v) => procs::draw(f, app, area, &v),
        Modal::Sessions(v) => sessions::draw(f, app, area, &v),
        Modal::Fork(form) => fork::draw(f, app, area, &form),
        Modal::Rename(r) => rename::draw(f, app, area, &r),
        Modal::ResolveOffer(o) => resolve::draw(f, app, area, &o),
        Modal::Gc(g) => gc::draw(f, app, area, &g),
        Modal::Doctor(d) => doctor::draw(f, app, area, d),
        Modal::Removals(v) => log::draw(f, app, area, v),
        Modal::Stats(v) => stats::draw(f, app, area, v),
        Modal::Settings(v) => settings::draw(f, app, area, v),
        Modal::Diff(mut v) => {
            crate::diffview::draw(f, app, area, &mut v);
            // Drawing settles scroll and rows: keep them for the next frame.
            if matches!(app.modal, Some(Modal::Diff(_))) {
                app.modal = Some(Modal::Diff(v));
            }
        }
        Modal::Job(id) => job::draw(f, app, area, id),
        Modal::AddRepo(v) => crate::add_repo::draw(f, app, area, &v),
    }
}

pub(crate) fn modal_block<'a>(title_spans: Vec<Span<'a>>) -> Block<'a> {
    panel(title_spans, true).padding(ratatui::widgets::Padding::new(2, 2, 1, 1))
}

/// Dims everything behind a centered modal and makes a click outside it close
/// it (the footer stays clickable).
pub(crate) fn open_modal(f: &mut Frame, hits: &mut Vec<(Rect, Hit)>, area: Rect, rect: Rect) {
    dim_backdrop(f, area);
    f.render_widget(Clear, rect);
    let above_footer = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
    hits.push((above_footer, Hit::Dismiss));
    hits.push((rect, Hit::Inert));
}

pub(crate) fn key_hit(c: char) -> Hit {
    Hit::Key(KeyCode::Char(c), KeyModifiers::NONE)
}

/// A button that can't act right now: muted, no fill, even when focused.
pub(crate) fn button_off<'a>(label: &str) -> Span<'a> {
    Span::styled(format!(" {label} "), muted().add_modifier(Modifier::DIM))
}

pub(crate) fn button<'a>(label: &str, focused: bool, danger: bool) -> Span<'a> {
    let s = format!(" {label} ");
    if focused {
        Span::styled(
            s,
            Style::new()
                .bg(if danger { RED } else { BOTTLE })
                .fg(IVORY)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(s, muted().add_modifier(Modifier::REVERSED))
    }
}
