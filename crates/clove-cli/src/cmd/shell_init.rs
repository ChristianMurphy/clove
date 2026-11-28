use crate::args::ShellInitArgs;
use crate::render::*;
use crate::shell;
use anstream::eprintln;
use anyhow::{Context, Result};

pub fn shell_init(a: &ShellInitArgs) -> Result<()> {
    let sh = a
        .shell
        .or_else(shell::detect)
        .context("can't tell your shell from $SHELL; pass zsh, bash or fish")?;
    if a.install {
        let (path, changed) = shell::install(sh)?;
        if changed {
            eprintln!("{} added to {}", paint(GREEN, "✓"), tilde(&path));
            eprintln!("open a new terminal (or `source {}`) to use it", tilde(&path));
        } else {
            eprintln!("{} already in {}", paint(GREEN, "✓"), tilde(&path));
        }
    } else {
        print!("{}", shell::init(sh));
    }
    Ok(())
}

/// This shell loaded clove's integration before an upgrade: cd works, but
/// newer parts (each clone's environment) need a fresh shell.
pub fn hint_shell_reload() {
    eprintln!(
        "  {} {}",
        paint(YELLOW, "!"),
        paint(
            YELLOW,
            "this shell has clove's integration from an older version, so the clone's environment won't load: open a new terminal (or run `exec $SHELL`)"
        )
    );
}

pub fn hint_shell_init() {
    eprintln!(
        "{}",
        paint(
            DIM,
            "tip: run `clove shell-init --install` so clove can cd for you (and complete names)"
        )
    );
}
