mod args;
mod brand;
mod cmd;
mod complete;
mod ctx;
#[cfg(test)]
mod e2e_coverage;
mod output;
#[cfg(test)]
mod reference;
mod render;
mod shell;

use anstream::eprintln;
use args::{Cli, Cmd};
use clap::{CommandFactory, Parser};
use ctx::{Ctx, Reported};
use render::{DIM, RED, paint};

fn main() {
    clap_complete::CompleteEnv::with_factory(Cli::command).complete();
    let cli = Cli::parse();
    let hint = wants_upgrade_hint(&cli);
    // The context (its reporter's live line) is gone before anything else prints.
    let res = cmd::run(&Ctx::new(&cli), cli.cmd.as_ref());
    if let Err(e) = res {
        if e.downcast_ref::<Reported>().is_none() {
            if cli.json {
                let _ = output::emit_line(&output::Error {
                    error: format!("{e:#}"),
                });
            } else {
                eprintln!("{} {e:#}", paint(RED, "error:"));
            }
        }
        std::process::exit(1);
    }
    if hint && let Some(v) = clove_core::upgrade::hint() {
        eprintln!(
            "{}",
            paint(DIM, format!("clove v{v} is available: clove upgrade"))
        );
    }
}

/// Commands a person typed in a terminal get the "new version" hint; ones
/// that scripts, shells and hooks run, or that print paths, don't.
fn wants_upgrade_hint(cli: &Cli) -> bool {
    let quiet_cmd = matches!(
        cli.cmd,
        None | Some(
            Cmd::Upgrade(_)
                | Cmd::Hook(_)
                | Cmd::ShellInit(_)
                | Cmd::CheckPrs
                | Cmd::RemovePending
                | Cmd::Spare(_)
                | Cmd::Cd(_)
                | Cmd::Path(_)
                | Cmd::Run(_)
                | Cmd::Guide
                | Cmd::Tui
        )
    );
    !quiet_cmd && !cli.json && std::env::var_os("CLOVE_NO_UPDATE_CHECK").is_none() && ctx::tty()
}
