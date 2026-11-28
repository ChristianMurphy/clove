use crate::args::StatsArgs;
use crate::ctx::Ctx;
use crate::output;
use crate::render::*;
use anstream::println;
use anyhow::Result;
use clove_core::stats::{FAST_MS, RERAN_MS};

pub fn stats(ctx: &Ctx, a: &StatsArgs) -> Result<()> {
    let repos = ctx.targets(a.all_repos)?;
    if ctx.json {
        let v: Vec<_> = repos
            .iter()
            .map(|c| {
                let mut created = c.created();
                created.truncate(a.limit);
                output::RepoStats {
                    repo: c.name.clone(),
                    root: c.root.clone(),
                    stats: c.stats(),
                    created,
                    golden_builds: c.golden_builds(),
                }
            })
            .collect();
        return output::emit(&v);
    }
    let now = clove_core::util::now_unix();
    for (i, c) in repos.iter().enumerate() {
        if i > 0 {
            println!();
        }
        let created = c.created();
        let s = clove_core::stats::stats(&created, &c.golden_builds());
        if s.clones == 0 {
            println!("{}  {}", paint(BOLD, &c.name), paint(DIM, "no clones made yet"));
            continue;
        }
        println!(
            "{}  {} clone{} · median {} · p90 {} · {} of {} under {}",
            paint(BOLD, &c.name),
            s.clones,
            plural(s.clones),
            paint(BOLD, secs(s.median_ms)),
            secs(s.p90_ms),
            s.fast,
            s.clones,
            secs(FAST_MS),
        );
        if let Some(m) = s.clean_median_ms {
            println!(
                "  {} median {} when no setup step had to rerun",
                paint(GREEN, "clove itself:"),
                paint(BOLD, secs(m)),
            );
        }
        if s.reran > 0 {
            println!(
                "  {} {} of {} reran setup (over {}): the branch changed what the golden image had set up",
                paint(YELLOW, "setup:"),
                s.reran,
                s.clones,
                secs(RERAN_MS),
            );
        }
        if let Some(g) = s.golden_median_ms {
            println!(
                "  {} {} build{} logged · median {}",
                paint(DIM, "golden:"),
                s.golden_builds,
                plural(s.golden_builds),
                secs(g),
            );
        }
        println!(
            "\n  {}",
            paint(DIM, "WHERE THE TIME GOES (median, when the step ran)")
        );
        // Bars are on the scale of a clone that reran nothing, so clove's own
        // steps stay readable; a rerun step past it overflows with ▸.
        let scale = s.clean_median_ms.unwrap_or(s.median_ms).max(1.0);
        let name_w = s.steps.iter().map(|x| x.step.len()).max().unwrap_or(4);
        for x in &s.steps {
            if x.max_ms < 5.0 {
                continue;
            }
            let cells = ((x.median_ms / scale) * 24.0).round().max(1.0) as usize;
            let bar = if cells > 24 {
                format!("{}▸", "█".repeat(24))
            } else {
                "█".repeat(cells)
            };
            let runs = if x.runs < s.clones {
                paint(DIM, format!("  in {} of {}", x.runs, s.clones))
            } else {
                String::new()
            };
            let style = if x.step.starts_with("setup ") {
                YELLOW
            } else {
                CYAN
            };
            println!(
                "  {:<name_w$}  {:>6}  {}  {}{runs}",
                x.step,
                secs(x.median_ms),
                paint(DIM, format!("p90 {:>6}", secs(x.p90_ms))),
                paint(style, bar),
            );
        }
        println!("\n  {}", paint(DIM, "RECENT"));
        let mut t = Table::new(&["WHEN", "NAME", "TOTAL", "MOUNT", "CHECKOUT", "SETUP", "OTHER"]);
        for e in created.iter().take(a.limit) {
            let step = |name: &str| e.timings.iter().find(|t| t.step == name).map(|t| t.ms);
            let fmt = |ms: Option<f64>| ms.map(secs).unwrap_or_else(|| "–".into());
            let total_style = if e.total_ms < FAST_MS {
                GREEN
            } else if e.reran() {
                YELLOW
            } else {
                RED
            };
            let other = e.untimed_ms()
                + e.timings
                    .iter()
                    .filter(|t| {
                        !["mount", "checkout"].contains(&t.step.as_str()) && !t.step.starts_with("setup ")
                    })
                    .map(|t| t.ms)
                    .sum::<f64>();
            t.row(vec![
                styled(DIM, clove_core::history::ago(now.saturating_sub(e.at))),
                styled(BOLD, e.name.clone()),
                styled(total_style, secs(e.total_ms)),
                cell(fmt(step("mount"))),
                cell(fmt(step("checkout"))),
                if e.reran() {
                    styled(YELLOW, secs(e.setup_ms()))
                } else {
                    cell(secs(e.setup_ms()))
                },
                styled(DIM, secs(other)),
            ]);
        }
        t.print();
    }
    Ok(())
}
