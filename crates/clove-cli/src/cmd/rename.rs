use crate::args::RenameArgs;
use crate::ctx::Ctx;
use crate::output;
use crate::render::*;
use crate::shell;
use anstream::eprintln;
use anyhow::{Context, Result};
use std::path::Path;

pub fn rename(ctx: &Ctx, a: &RenameArgs) -> Result<()> {
    let c = ctx.repo()?;
    let name = c.resolve(&a.clone)?;
    let meta = c.clone_meta(&name)?.context("clone record missing")?;
    // A shell standing in the clone follows it to the new path, so it
    // doesn't count as a user; without shell integration it does.
    let cwd = std::env::current_dir()
        .ok()
        .filter(|d| d.starts_with(&meta.mount));
    let follow = cwd.is_some() && std::env::var_os("CLOVE_CD_FILE").is_some();
    let opts = clove_core::RenameOptions {
        branch: match (a.branch.clone(), a.keep_branch) {
            (Some(b), _) => clove_core::BranchChoice::To(b),
            (None, true) => clove_core::BranchChoice::Keep,
            (None, false) => clove_core::BranchChoice::Auto,
        },
        force: a.force,
        ignore_pids: if follow {
            vec![std::os::unix::process::parent_id() as i32]
        } else {
            vec![]
        },
    };
    let done = c.rename(&name, &a.new_name, &opts, ctx.reporter())?;
    if !ctx.json
        && done
            .branch_note
            .as_deref()
            .is_some_and(|n| n.contains("was pushed"))
        && let Some(b) = &done.old_branch
    {
        eprintln!(
            "  {}",
            paint(DIM, format!("`--branch <name>` renames {b} anyway"))
        );
    }
    if let Some(d) = cwd {
        let rel = d.strip_prefix(&meta.mount).unwrap_or(Path::new(""));
        let to = done.clone.path.parent().unwrap_or(&done.clone.path).join(rel);
        shell::request_cd(if to.is_dir() { &to } else { &done.clone.path });
    }
    if ctx.json {
        return output::emit(&done);
    }
    let mut line = format!(
        "{} {} → {} {}",
        paint(GREEN, "●"),
        done.from,
        paint(BOLD, &done.clone.name),
        tilde(&done.clone.path)
    );
    if done.branch_renamed
        && let (Some(old), Some(new)) = (&done.old_branch, &done.clone.branch)
    {
        line.push_str(&format!("\n  branch {old} → {}", paint(BOLD, new)));
    }
    eprintln!("{line}");
    Ok(())
}
