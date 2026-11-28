use crate::args::{AgentsAction, AgentsArgs};
use crate::ctx::Ctx;
use crate::output;
use crate::render::*;
use anstream::eprintln;
use anyhow::Result;
use clove_core::agents::{self, State};

pub fn guide() -> Result<()> {
    print!("{}", agents::GUIDE);
    Ok(())
}

pub fn agents(ctx: &Ctx, a: &AgentsArgs) -> Result<()> {
    let (ts, verb, no_targets, skipped) = match a.action {
        AgentsAction::Install => {
            let report = agents::install_with_report()?;
            if report.opencode_skipped {
                eprintln!("{}", agents::OPENCODE_SKIPPED_NOTICE);
            }
            (report.changed, "installed", !report.has_targets, report.skipped)
        }
        AgentsAction::Remove => (agents::remove()?, "removed", false, Vec::new()),
        AgentsAction::Status => {
            let ts = agents::status()?;
            let no_targets = ts.is_empty();
            (ts, "", no_targets, Vec::new())
        }
    };
    if ctx.json {
        for t in &skipped {
            eprintln!(
                "skipped {} ({}): existing file was not written by clove",
                t.what,
                tilde(&t.path)
            );
        }
        return output::emit(&ts);
    }
    if no_targets {
        eprintln!(
            "no supported coding agent found (looked for ~/.claude, ~/.codex, ~/.pi/agent, \
             and opencode on PATH)"
        );
        return Ok(());
    }
    if ts.is_empty() && skipped.is_empty() && !verb.is_empty() {
        eprintln!("{} nothing to change", paint(GREEN, "✓"));
    }
    for t in &ts {
        let mark = match (verb, t.state) {
            ("", State::Installed) => paint(GREEN, "✓"),
            ("", State::Outdated) => paint(YELLOW, "!"),
            ("", State::Missing) => paint(DIM, "·"),
            _ => paint(GREEN, "✓"),
        };
        let what = match (verb, t.state) {
            ("", State::Installed) => "installed",
            ("", State::Outdated) => "outdated",
            ("", State::Missing) => "not installed",
            (v, _) => v,
        };
        eprintln!(
            "{mark} {:<28} {:<14} {}",
            t.what,
            what,
            paint(DIM, tilde(&t.path))
        );
    }
    for t in &skipped {
        eprintln!(
            "{} {:<28} {:<14} {} (not written by clove)",
            paint(YELLOW, "!"),
            t.what,
            "skipped",
            paint(DIM, tilde(&t.path))
        );
    }
    match (&a.action, agents::summary(&ts)) {
        (AgentsAction::Status, State::Installed) => {}
        (AgentsAction::Status, _) => eprintln!("\n{}", paint(BOLD, "clove agents install")),
        (AgentsAction::Install, _) if !ts.is_empty() => eprintln!(
            "\n{}",
            paint(
                DIM,
                "agents now reach for clove in repos it manages; `clove guide` is what they read. \
                 Restart running agent sessions to pick it up."
            )
        ),
        _ => {}
    }
    Ok(())
}
