use crate::args::PsArgs;
use crate::ctx::Ctx;
use crate::output;
use crate::render::*;
use anstream::eprintln;
use anyhow::{Result, bail};
use clove_core::{CloneProcess, Clove};
use std::collections::BTreeMap;

pub fn ps(ctx: &Ctx, a: &PsArgs) -> Result<()> {
    let c = ctx.repo()?;
    let names: Vec<String> = if a.all {
        vec![]
    } else if a.clones.is_empty() {
        // Outside a clone: all of them.
        c.resolve(".").map(|n| vec![n]).unwrap_or_default()
    } else {
        a.clones.iter().map(|q| c.resolve(q)).collect::<Result<_>>()?
    };
    let asked = !names.is_empty();
    let found = c.processes(&names)?;
    let pending = c.pending_removals();
    if a.stop {
        return stop(ctx, &c, &found, a);
    }
    if ctx.json {
        return output::emit(&found);
    }
    let now_idle: Vec<&String> = found
        .iter()
        .filter(|(_, l)| l.is_empty())
        .map(|(n, _)| n)
        .collect();
    let mut first = true;
    for (name, list) in &found {
        if list.is_empty() && !(asked && found.len() == 1) {
            continue;
        }
        if !first {
            eprintln!();
        }
        first = false;
        let waiting = if pending.contains(name) {
            paint(CYAN, "  removing when free: it goes once these exit")
        } else {
            String::new()
        };
        eprintln!("{}{waiting}", paint(BOLD, name));
        if list.is_empty() {
            eprintln!("  {}", paint(DIM, "nothing uses it"));
            continue;
        }
        let mut t = Table::new(&["  PID", "PROGRAM", "RUNS IN", "PORTS", "AGE", "COMMAND"]);
        for p in list {
            let ports = p.ports.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
            let age = p.age_secs.map(clove_core::util::human_age).unwrap_or_default();
            let mut args = p.args.clone();
            if let Some((cut, _)) = args.char_indices().nth(60) {
                args = format!("{}…", &args[..cut]);
            }
            t.row(vec![
                cell(format!("  {}", p.pid)),
                // A helper clove stops itself: dim, and said so.
                if p.helper {
                    styled(DIM, format!("{} (helper)", p.label))
                } else {
                    styled(BOLD, p.label.clone())
                },
                cell(runs_in(p)),
                styled(CYAN, ports),
                styled(DIM, age),
                styled(DIM, args),
            ]);
        }
        t.print();
    }
    if !asked || found.len() > 1 {
        let idle = now_idle.len();
        if first {
            eprintln!("{}", paint(DIM, "nothing uses any clone"));
        } else if idle > 0 {
            eprintln!(
                "\n{}",
                paint(DIM, format!("{idle} other clone{}: nothing", plural(idle)))
            );
        }
    }
    Ok(())
}

/// "Ghostty › claude", "tmux", "no app": where a process runs.
fn runs_in(p: &CloneProcess) -> String {
    match (&p.app, &p.via) {
        (Some(a), Some(v)) => format!("{a} › {v}"),
        (Some(a), None) => a.clone(),
        (None, Some(v)) => v.clone(),
        (None, None) => "no app".into(),
    }
}

fn stop(ctx: &Ctx, c: &Clove, found: &BTreeMap<String, Vec<CloneProcess>>, a: &PsArgs) -> Result<()> {
    let pids = &a.pids;
    let wanted = |p: &CloneProcess| pids.is_empty() || pids.contains(&p.pid);
    let targets: Vec<(&String, &CloneProcess)> = found
        .iter()
        .flat_map(|(n, l)| l.iter().map(move |p| (n, p)))
        .filter(|(_, p)| wanted(p) && p.keep.is_none())
        .collect();
    let missing: Vec<i32> = pids
        .iter()
        .copied()
        .filter(|pid| !found.values().flatten().any(|p| p.pid == *pid))
        .collect();
    if !missing.is_empty() && targets.is_empty() {
        bail!(
            "no clone here is used by pid {}",
            missing.iter().map(i32::to_string).collect::<Vec<_>>().join(", ")
        );
    }
    if !targets.is_empty() && !a.yes && ctx.interactive() {
        let details: Vec<String> = targets
            .iter()
            .map(|(n, p)| format!("{n}: {} (pid {}) in {}", p.label, p.pid, runs_in(p)))
            .collect();
        let n = targets.len();
        let question = format!("Stop {n} process{}?", if n == 1 { "" } else { "es" });
        if !ask(&question, &details, false)? {
            return Ok(());
        }
    }
    let mut results = BTreeMap::new();
    for (name, list) in found {
        let mine: Vec<i32> = list.iter().filter(|p| wanted(p)).map(|p| p.pid).collect();
        if mine.is_empty() {
            continue;
        }
        let res = c.stop_processes(name, Some(&mine), a.kill)?;
        if !ctx.json {
            let label = |pid: i32| {
                list.iter()
                    .find(|p| p.pid == pid)
                    .map_or_else(|| format!("pid {pid}"), |p| format!("{} (pid {pid})", p.label))
            };
            for &pid in &res.stopped {
                eprintln!("  {} stopped {}", paint(GREEN, "✓"), label(pid));
            }
            for &pid in &res.running {
                eprintln!(
                    "  {} {} still runs; --kill ends it",
                    paint(YELLOW, "!"),
                    label(pid)
                );
            }
            for r in &res.refused {
                eprintln!("  {} kept {}: {}", paint(DIM, "-"), label(r.pid), r.reason);
            }
            for n in &res.removed {
                eprintln!("  {} removed {n}: nothing uses it now", paint(GREEN, "✓"));
            }
        }
        results.insert(name.clone(), res);
    }
    if ctx.json {
        return output::emit(&output::PsStop {
            clones: results,
            not_found: missing,
        });
    }
    for pid in &missing {
        eprintln!("  {} pid {pid} uses none of these clones", paint(DIM, "-"));
    }
    if results.is_empty() {
        eprintln!("{}", paint(DIM, "nothing to stop"));
    }
    Ok(())
}
