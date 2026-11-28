use crate::args::DiffArgs;
use crate::ctx::Ctx;
use crate::output;
use crate::render::*;
use anstream::{eprintln, println};
use anyhow::Result;
use clove_core::patch::{self, Change};
use std::io::{IsTerminal, Write};

pub fn diff(ctx: &Ctx, a: &DiffArgs) -> Result<()> {
    let c = ctx.repo()?;
    let name = c.resolve(a.clone.as_deref().unwrap_or("."))?;
    let d = c.diff(&name)?;
    let files = patch::parse(&d.patch);
    if ctx.json {
        let files = files
            .iter()
            .map(|f| output::DiffFile {
                path: &f.path,
                old_path: &f.old_path,
                change: &f.change,
                added: f.added,
                removed: f.removed,
                binary: f.binary,
                fold: patch::fold(f, patch::attrs_of(&d, &f.path)),
                group: patch::group_of(&f.path, &d.packages).0,
            })
            .collect();
        return output::emit(&output::Diff { diff: &d, files });
    }
    if files.is_empty() {
        eprintln!("{name} matches {}: nothing committed, staged or modified", d.base);
        return Ok(());
    }
    if a.stat || a.packages {
        let (added, removed) = files
            .iter()
            .fold((0, 0), |(a, r), f| (a + f.added, r + f.removed));
        let nums = |a: u32, r: u32| {
            format!(
                "{} {}",
                paint(GREEN, format!("{:>6}", format!("+{a}"))),
                paint(RED, format!("{:<6}", format!("−{r}")))
            )
        };
        if a.packages {
            let mut groups: Vec<(String, u32, u32, usize)> = vec![];
            for f in &files {
                let key = patch::group_of(&f.path, &d.packages).0;
                match groups.iter_mut().find(|g| g.0 == key) {
                    Some(g) => {
                        g.1 += f.added;
                        g.2 += f.removed;
                        g.3 += 1;
                    }
                    None => groups.push((key, f.added, f.removed, 1)),
                }
            }
            groups.sort_by_key(|g| std::cmp::Reverse(g.1 + g.2));
            for (key, a, r, n) in &groups {
                let label = if key.is_empty() { "(repository root)" } else { key };
                println!(
                    "{} {label} {}",
                    nums(*a, *r),
                    paint(DIM, format!("{n} file{}", plural(*n)))
                );
            }
        } else {
            for f in &files {
                let mark = match f.change {
                    Change::Added => paint(GREEN, "A"),
                    Change::Deleted => paint(RED, "D"),
                    Change::Renamed => paint(CYAN, "R"),
                    Change::Modified => paint(YELLOW, "M"),
                };
                let from = f
                    .old_path
                    .as_ref()
                    .map(|o| paint(DIM, format!(" ← {o}")))
                    .unwrap_or_default();
                let bin = if f.binary {
                    paint(DIM, " binary")
                } else {
                    String::new()
                };
                println!("{} {mark} {}{from}{bin}", nums(f.added, f.removed), f.path);
            }
        }
        println!(
            "{} {}",
            nums(added, removed),
            paint(
                DIM,
                format!(
                    "{} files vs {} (from {})",
                    files.len(),
                    d.base,
                    &d.merge_base[..d.merge_base.len().min(10)]
                )
            )
        );
        return Ok(());
    }
    if !std::io::stdout().is_terminal() {
        // `clove diff | head` closes the pipe early: that is not an error.
        let _ = std::io::stdout().write_all(d.patch.as_bytes());
        return Ok(());
    }
    // In a terminal: colour it like git, and page it like git.
    let mut out = String::with_capacity(d.patch.len() + d.patch.len() / 8);
    for line in d.patch.lines() {
        let style = if line.starts_with("diff --git") || line.starts_with("+++ ") || line.starts_with("--- ")
        {
            BOLD
        } else if line.starts_with("@@") {
            CYAN
        } else if line.starts_with('+') {
            GREEN
        } else if line.starts_with('-') {
            RED
        } else {
            out.push_str(line);
            out.push('\n');
            continue;
        };
        out.push_str(&paint(style, line));
        out.push('\n');
    }
    page(&out)
}

/// Writes through `$PAGER` (default `less -FRX`), or straight out without one.
fn page(text: &str) -> Result<()> {
    let pager = std::env::var("PAGER").ok().filter(|p| !p.trim().is_empty());
    let mut cmd = match &pager {
        Some(p) => {
            let mut c = std::process::Command::new("sh");
            c.arg("-c").arg(p);
            c
        }
        None => {
            let mut c = std::process::Command::new("less");
            c.arg("-FRX");
            c
        }
    };
    match cmd.stdin(std::process::Stdio::piped()).spawn() {
        Ok(mut child) => {
            if let Some(mut stdin) = child.stdin.take() {
                // A pager quit early closes the pipe: not an error.
                let _ = stdin.write_all(text.as_bytes());
            }
            child.wait()?;
        }
        Err(_) => {
            let _ = std::io::stdout().write_all(text.as_bytes());
        }
    }
    Ok(())
}
