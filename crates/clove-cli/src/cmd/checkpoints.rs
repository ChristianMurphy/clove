use crate::args::{CheckpointArgs, CheckpointsArgs, RewindArgs};
use crate::ctx::Ctx;
use crate::output;
use crate::render::*;
use anstream::eprintln;
use anyhow::Result;

pub fn checkpoint(ctx: &Ctx, a: &CheckpointArgs) -> Result<()> {
    let c = ctx.repo()?;
    let name = c.resolve(&a.clone)?;
    if a.drop {
        let id = a.label.as_deref().unwrap_or_default();
        c.drop_checkpoint(&name, id)?;
        if ctx.json {
            return output::emit(&output::Dropped { dropped: id });
        }
        eprintln!("  {} {name}: dropped {id}", paint(DIM, "-"));
        return Ok(());
    }
    if !ctx.json {
        eprintln!("{} {}", paint(GREEN, "checkpoint"), paint(BOLD, &name));
    }
    let cp = c.checkpoint(&name, a.label.as_deref(), ctx.reporter())?;
    if ctx.json {
        return output::emit(&cp);
    }
    eprintln!(
        "\n{} {} {}",
        paint(GREEN, "●"),
        paint(BOLD, format!("{name}@{}", cp.meta.id)),
        paint(DIM, format!("saved in {}", secs(cp.meta.took_ms)))
    );
    Ok(())
}

pub fn list(ctx: &Ctx, a: &CheckpointsArgs) -> Result<()> {
    let c = ctx.repo()?;
    let name = c.resolve(a.clone.as_deref().unwrap_or("."))?;
    let list = c.checkpoints(&name)?;
    if ctx.json {
        return output::emit(&list);
    }
    if list.is_empty() {
        eprintln!("{name} has no checkpoints; `clove checkpoint {name}` makes one");
        return Ok(());
    }
    let now = clove_core::util::now_unix();
    let mut t = Table::new(&["NAME", "AGE", "HEAD", "OWN", "TOOK"]);
    for i in &list {
        let head = match (&i.meta.branch, &i.meta.head) {
            (Some(b), Some(h)) => format!("{b} {}", &h[..h.len().min(8)]),
            (None, Some(h)) => h[..h.len().min(8)].to_string(),
            _ => "-".into(),
        };
        let id = if i.meta.auto {
            styled(DIM, &i.meta.id)
        } else {
            cell(&i.meta.id)
        };
        t.row(vec![
            id,
            cell(clove_core::util::human_age(now.saturating_sub(i.meta.created_at))),
            cell(head),
            cell(clove_core::util::human_bytes(i.own_bytes)),
            cell(secs(i.meta.took_ms)),
        ]);
    }
    t.print();
    Ok(())
}

pub fn rewind(ctx: &Ctx, a: &RewindArgs) -> Result<()> {
    let c = ctx.repo()?;
    let name = c.resolve(&a.clone)?;
    // Our own working directory would hold the volume.
    let cwd = std::env::current_dir().ok();
    let inside = cwd
        .as_ref()
        .zip(c.clone_meta(&name)?)
        .is_some_and(|(d, m)| d.starts_with(&m.mount));
    if inside {
        std::env::set_current_dir(&c.root)?;
    }
    if !ctx.json {
        eprintln!("{} {}", paint(YELLOW, "rewind"), paint(BOLD, &name));
    }
    let opts = clove_core::RewindOptions {
        id: a.label.clone(),
        force: a.force,
        no_save: a.no_save,
    };
    let done = c.rewind(&name, &opts, ctx.reporter())?;
    if ctx.json {
        return output::emit(&done);
    }
    eprintln!(
        "\n{} {} {}",
        paint(GREEN, "●"),
        paint(BOLD, format!("{name}@{}", done.to)),
        paint(DIM, format!("restored in {}", secs(done.total_ms)))
    );
    if let Some((b, from)) = &done.branch_moved {
        eprintln!(
            "  {} moved {b} back from {}",
            paint(DIM, "·"),
            &from[..from.len().min(8)]
        );
    }
    if let Some(s) = &done.saved {
        eprintln!("  {} undo with `clove rewind {name} {s}`", paint(DIM, "·"));
    }
    if inside || a.force {
        eprintln!(
            "  {} a shell inside the clone needs `cd $PWD` to see it",
            paint(DIM, "·")
        );
    }
    Ok(())
}
