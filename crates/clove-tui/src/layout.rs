//! Building blocks the views share: panels and rows, modals and their
//! buttons, checkboxes, and the clone list's columns.

use crate::fmt::width;
use crate::keys::Hint;
use crate::model::Hit;
use crate::theme::*;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyModifiers};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};

pub fn panel<'a>(title_spans: Vec<Span<'a>>, focus: bool) -> Block<'a> {
    let mut t = vec![Span::raw(" ")];
    t.extend(title_spans);
    t.push(Span::raw(" "));
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(if focus { fg(BOTTLE) } else { border() })
        .title(Line::from(t))
}

pub fn put(f: &mut Frame, area: Rect, line: Line) {
    if area.width > 0 && area.height > 0 {
        f.render_widget(Paragraph::new(line), area);
    }
}

pub fn row(area: Rect, i: u16) -> Rect {
    Rect::new(area.x, area.y + i, area.width, 1).intersection(area)
}

pub fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    )
}

pub fn line_width(l: &Line) -> usize {
    l.spans.iter().map(|s| width(&s.content)).sum()
}

/// A thin scrollbar on a border column: `│` track, `┃` thumb.
pub fn scrollbar(f: &mut Frame, track: Rect, offset: usize, view: usize, len: usize) {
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

fn dim_backdrop(f: &mut Frame, area: Rect) {
    f.buffer_mut()
        .set_style(area, Style::new().add_modifier(Modifier::DIM));
}

pub fn kv<'a>(label: &'a str, value: Vec<Span<'a>>) -> Line<'a> {
    let mut s = vec![Span::styled(format!("{label:<8}"), muted())];
    s.extend(value);
    Line::from(s)
}

pub fn empty_state(f: &mut Frame, area: Rect, mut lines: Vec<Line>) {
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

// ---- modals ------------------------------------------------------------

/// Rows a modal block's border and padding take around its lines.
pub const MODAL_PAD_H: u16 = 4;
/// Columns they take.
pub const MODAL_PAD_W: u16 = 6;

/// A modal's width: `want`, or less to keep two columns free on each side.
pub fn modal_width(area: Rect, want: u16) -> u16 {
    want.min(area.width.saturating_sub(4))
}

/// The width a modal `w` wide has for its lines.
pub fn inner_width(w: u16) -> usize {
    w.saturating_sub(MODAL_PAD_W) as usize
}

/// A modal `w` wide around `lines` lines, centered in `area`.
pub fn modal_rect(area: Rect, w: u16, lines: usize) -> Rect {
    centered(area, w, lines as u16 + MODAL_PAD_H)
}

/// The same, keeping a row free above and below: for views that scroll.
pub fn tall_modal_rect(area: Rect, w: u16, lines: usize) -> Rect {
    let h = (lines as u16 + MODAL_PAD_H).min(area.height.saturating_sub(2));
    centered(area, w, h)
}

/// Room for a name after a modal title's `prefix`: the modal width less the
/// prefix, the corners and the title's padding.
pub fn title_room(w: u16, prefix: &str) -> usize {
    (w as usize).saturating_sub(width(prefix) + 7)
}

pub fn modal_block<'a>(title_spans: Vec<Span<'a>>) -> Block<'a> {
    panel(title_spans, true).padding(ratatui::widgets::Padding::new(2, 2, 1, 1))
}

/// Dims everything behind a centered modal and makes a click outside it close
/// it (the footer stays clickable).
pub fn open_modal(f: &mut Frame, hits: &mut Vec<(Rect, Hit)>, area: Rect, rect: Rect) {
    dim_backdrop(f, area);
    f.render_widget(Clear, rect);
    let above_footer = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
    hits.push((above_footer, Hit::Dismiss));
    hits.push((rect, Hit::Inert));
}

pub fn key_hit(c: char) -> Hit {
    Hit::Key(KeyCode::Char(c), KeyModifiers::NONE)
}

/// A button that can't act right now: muted, no fill, even when focused.
pub fn button_off<'a>(label: &str) -> Span<'a> {
    Span::styled(format!(" {label} "), muted().add_modifier(Modifier::DIM))
}

pub fn button<'a>(label: &str, focused: bool, danger: bool) -> Span<'a> {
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

/// Clickable things laid out on one line of a modal's text, placed once the
/// modal's inner rect is known: (column, width, what a click does).
pub struct Clickable {
    line: u16,
    spots: Vec<(u16, u16, Hit)>,
}

/// Buttons right-aligned on a new last line of `lines`, `iw` wide, two
/// columns apart.
pub fn buttons<'a>(lines: &mut Vec<Line<'a>>, iw: usize, buttons: Vec<(Span<'a>, Hit)>) -> Clickable {
    let total =
        buttons.iter().map(|(b, _)| width(&b.content)).sum::<usize>() + 2 * buttons.len().saturating_sub(1);
    let mut x = iw.saturating_sub(total) as u16;
    let mut spans = vec![Span::raw(" ".repeat(x as usize))];
    let mut spots = vec![];
    for (i, (b, hit)) in buttons.into_iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw("  "));
            x += 2;
        }
        let w = width(&b.content) as u16;
        spots.push((x, w, hit));
        spans.push(b);
        x += w;
    }
    let line = lines.len() as u16;
    lines.push(Line::from(spans));
    Clickable { line, spots }
}

/// Keys shown where they act, `key label`, three columns apart, on a new
/// last line of `lines`; each one replays its key when clicked.
pub fn key_row<'a>(lines: &mut Vec<Line<'a>>, keys: &[(Hint, String)]) -> Clickable {
    let mut spans = vec![];
    let mut spots = vec![];
    let mut x = 0u16;
    for (h, label) in keys {
        let kw = (width(h.key) + width(label)) as u16;
        spots.push((x, kw, Hit::Key(h.code, KeyModifiers::NONE)));
        spans.extend([
            Span::styled(h.key, key()),
            Span::styled(label.clone(), muted()),
            Span::raw("   "),
        ]);
        x += kw + 3;
    }
    let line = lines.len() as u16;
    lines.push(Line::from(spans));
    Clickable { line, spots }
}

impl Clickable {
    /// Records the buttons' hits, when their line shows in `inner`.
    pub fn place(&self, inner: Rect, hits: &mut Vec<(Rect, Hit)>) {
        let y = inner.y + self.line;
        if y < inner.bottom() {
            for &(x, w, hit) in &self.spots {
                hits.push((Rect::new(inner.x + x, y, w, 1), hit));
            }
        }
    }

    /// Records the keys' hits, cut to `inner`.
    pub fn place_clipped(&self, inner: Rect, hits: &mut Vec<(Rect, Hit)>) {
        for &(x, w, hit) in &self.spots {
            let r = Rect::new(inner.x + x, inner.y + self.line, w, 1).intersection(inner);
            if !r.is_empty() {
                hits.push((r, hit));
            }
        }
    }
}

/// The mark left of the focused row of a list or form.
pub fn focus_mark<'a>(on: bool) -> Span<'a> {
    if on {
        Span::styled("› ", fg(BOTTLE).add_modifier(Modifier::BOLD))
    } else {
        Span::raw("  ")
    }
}

/// A checkbox row: the cursor, `[x]` or `[ ]`, the label (bold while
/// focused), then `rest` as styled.
pub fn checkbox<'a>(focused: bool, on: bool, label: impl Into<String>, rest: Vec<Span<'a>>) -> Line<'a> {
    let mark = if on {
        Span::styled("[x] ", key())
    } else {
        Span::styled("[ ] ", muted())
    };
    let style = if focused { bold() } else { Style::new() };
    let mut spans = vec![focus_mark(focused), mark, Span::styled(label.into(), style)];
    spans.extend(rest);
    Line::from(spans)
}

// ---- the clone list's columns ------------------------------------------

/// Columns between the cells of a list row.
pub const GAP: usize = 2;
/// Widths of the fixed cells: CHANGES, AGE and SIZE.
const CHANGES_W: usize = 11;
const AGE_W: usize = 4;
const SIZE_W: usize = 6;

/// Widths of the clone list's cells; the clones and worktrees panels share them.
pub struct Cols {
    pub name: usize,
    pub branch: usize,
    pub changes: usize,
    pub age: usize,
    pub size: usize,
    /// 0 when the path doesn't fit.
    pub path: usize,
}

/// Where a row's cells go in its rect `r`.
pub struct Cells {
    pub dot: Rect,
    pub name: Rect,
    pub branch: Rect,
    pub changes: Rect,
    pub size: Rect,
    pub path: Rect,
}

impl Cols {
    /// The rects of a row's cells: the dot, then each cell `GAP` apart.
    pub fn cells(&self, r: Rect) -> Cells {
        let mut x = r.x + GAP as u16;
        let mut cell = |w: usize| {
            let c = Rect::new(x, r.y, w as u16, 1).intersection(r);
            x = x.saturating_add((w + GAP) as u16);
            c
        };
        let name = cell(self.name);
        let branch = cell(self.branch);
        let changes = cell(self.changes);
        let _age = cell(self.age);
        let size = cell(self.size);
        let path = cell(self.path);
        Cells {
            dot: Rect::new(r.x, r.y, 1, 1).intersection(r),
            name,
            branch,
            changes,
            size,
            path,
        }
    }
}

/// Fits the columns in `w`: names and branches as wide as the longest (clones'
/// names widened by `extra`, their tree connectors), the path in what is left.
pub fn columns<'a>(
    names: impl Iterator<Item = (&'a str, usize)>,
    branches: impl Iterator<Item = Option<&'a str>>,
    w: usize,
) -> Cols {
    let (mut name, mut max_extra) = (None::<usize>, 0);
    for (n, extra) in names {
        name = Some(name.unwrap_or(0).max(width(n) + extra));
        max_extra = max_extra.max(extra);
    }
    // Tree connectors widen the name column, up to a point.
    let name = name.unwrap_or(4).clamp(4, 26 + max_extra.min(12));
    let branch = branches
        .map(|b| b.map(width).unwrap_or(10))
        .max()
        .unwrap_or(6)
        .clamp(6, 30);
    // The dot, then a gap before each of the five cells after the name.
    let fixed = GAP + CHANGES_W + AGE_W + SIZE_W + GAP * 5;
    let mut c = Cols {
        name,
        branch,
        changes: CHANGES_W,
        age: AGE_W,
        size: SIZE_W,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_sit_right_aligned_two_apart() {
        let mut lines = vec![Line::from("text")];
        let yes = Hit::Key(KeyCode::Char('y'), KeyModifiers::NONE);
        let no = Hit::Key(KeyCode::Esc, KeyModifiers::NONE);
        let b = buttons(
            &mut lines,
            56,
            vec![
                (button("remove", true, false), yes),
                (button("cancel", false, false), no),
            ],
        );
        assert_eq!(
            lines[1].to_string(),
            format!("{} remove    cancel ", " ".repeat(38))
        );
        let mut hits = vec![];
        b.place(Rect::new(10, 5, 56, 10), &mut hits);
        assert_eq!(
            hits,
            [(Rect::new(48, 6, 8, 1), yes), (Rect::new(58, 6, 8, 1), no)]
        );
        hits.clear();
        b.place(Rect::new(10, 5, 56, 1), &mut hits);
        assert!(hits.is_empty(), "a line below the modal's inner rect has no hits");
    }

    #[test]
    fn cells_follow_the_columns() {
        let cols = Cols {
            name: 10,
            branch: 8,
            changes: CHANGES_W,
            age: AGE_W,
            size: SIZE_W,
            path: 20,
        };
        let r = Rect::new(1, 3, 71, 1);
        let c = cols.cells(r);
        assert_eq!(
            [c.dot.x, c.name.x, c.branch.x, c.changes.x, c.size.x, c.path.x],
            [1, 3, 15, 25, 44, 52]
        );
        assert_eq!(c.path.right(), r.right(), "the path ends the row");
    }
}
