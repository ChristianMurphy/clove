//! `doctor`: machine and repo checks. Exits 1 when one fails, except with
//! --json, where the checks say so.

use crate::ctx::{Ctx, Reported};
use crate::output;
use crate::render::*;
use anstream::println;
use anyhow::Result;
use clove_core::doctor::{self, Level};

pub fn doctor(ctx: &Ctx) -> Result<()> {
    let mut checks = doctor::machine();
    if let Ok(c) = ctx.repo() {
        checks.extend(doctor::repo(&c));
    }
    if ctx.json {
        return output::emit(&checks);
    }
    for ch in &checks {
        let (sym, style) = match ch.level {
            Level::Ok => ("✓", GREEN),
            Level::Warn => ("!", YELLOW),
            Level::Fail => ("✗", RED),
        };
        println!("  {} {:<14} {}", paint(style, sym), ch.name, ch.detail);
        if let Some(fix) = &ch.fix {
            println!("    {} {}", paint(DIM, "fix:"), paint(BOLD, fix));
        }
    }
    if checks.iter().any(|c| c.level == Level::Fail) {
        return Err(Reported.into());
    }
    Ok(())
}
