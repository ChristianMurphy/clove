use super::service::heal_service;
use crate::args::{MountArgs, SpareArgs, UnmountArgs};
use crate::ctx::Ctx;
use crate::output;
use crate::render::*;
use anstream::eprintln;
use anyhow::Result;

pub fn mount(ctx: &Ctx, a: &MountArgs) -> Result<()> {
    if a.all_repos {
        heal_service();
    }
    let mut mounted = vec![];
    for c in &ctx.targets(a.all_repos)? {
        let names = if a.clones.is_empty() {
            c.clone_names()?
        } else {
            a.clones.iter().map(|q| c.resolve(q)).collect::<Result<_>>()?
        };
        for n in names {
            match c.mount(&n) {
                Ok(p) => mounted.push(p),
                Err(e) => eprintln!("{} {n}: {e:#}", paint(YELLOW, "!")),
            }
        }
        // At login (--all-repos) spares are gone with the reboot.
        c.spawn_spare_fill();
    }
    if ctx.json {
        return output::emit(&output::Mounted { mounted });
    }
    for p in mounted {
        eprintln!("  {} {}", paint(GREEN, "●"), tilde(&p));
    }
    Ok(())
}

pub fn unmount(ctx: &Ctx, a: &UnmountArgs) -> Result<()> {
    let c = ctx.repo()?;
    if a.clones.is_empty() && c.shared_volume() {
        c.unmount_volume(a.force)?;
        let root = c.clone_root();
        if ctx.json {
            return output::emit(&output::Unmounted {
                unmounted: vec![root],
            });
        }
        eprintln!("  {} {}", paint(DIM, "○"), tilde(&root));
        return Ok(());
    }
    let names = if a.clones.is_empty() {
        c.clone_names()?
    } else {
        a.clones.iter().map(|q| c.resolve(q)).collect::<Result<_>>()?
    };
    for n in &names {
        c.unmount(n, a.force)?;
        if !ctx.json {
            eprintln!("  {} {n}", paint(DIM, "○"));
        }
    }
    if ctx.json {
        return output::emit(&output::Unmounted { unmounted: names });
    }
    Ok(())
}

pub fn spare(ctx: &Ctx, a: &SpareArgs) -> Result<()> {
    let c = ctx.repo()?;
    if a.discard {
        c.discard_spare(false)?;
    } else {
        c.fill_spare(true)?;
    }
    let state = format!("{:?}", c.spare_state());
    if ctx.json {
        return output::emit(&output::Spare { spare: state });
    }
    eprintln!("{} spare: {state}", paint(DIM, "·"));
    Ok(())
}
