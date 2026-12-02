use super::prune::after_prune;
use super::service::heal_service;
use crate::args::RefreshArgs;
use crate::ctx::{Ctx, Reported};
use crate::output::{self, RefreshCancel, RepoRefresh};
use crate::render::*;
use anstream::eprintln;
use anyhow::Result;

pub fn refresh(ctx: &Ctx, a: &RefreshArgs) -> Result<()> {
    if a.cancel {
        return cancel(ctx, a);
    }
    if a.all_repos {
        heal_service();
    }
    clove_core::trap_cancel_signals();
    let r = ctx.reporter();
    let mut metas = vec![];
    let mut failed = false;
    for c in &ctx.targets(a.all_repos)? {
        if clove_core::signalled() {
            break;
        }
        if a.prs {
            // Background only: unmounted clones are not mounted to look inside.
            if c.config.prune.auto {
                // Checks too, and records each removal in the history.
                after_prune(c, c.auto_prune(r).ok(), ctx.json);
            } else {
                let _ = c.merge_checks(false);
            }
        }
        if a.if_stale {
            let _ = c.fetch_if_due();
            let fresh = c.freshness().ok().flatten();
            let skip = match &fresh {
                None => Some("no golden image".to_string()),
                Some(f) if f.refreshing.is_some() => Some("already refreshing".into()),
                Some(f) if f.stale && f.cancelled_at.is_some() => Some(
                    "refresh cancelled at this base commit; waits for new commits (`clove refresh` runs it now)".into(),
                ),
                Some(f) if !f.stale => Some("fresh".into()),
                _ => None,
            };
            if let Some(why) = skip {
                if !ctx.json {
                    eprintln!("{} {} {}", paint(DIM, "·"), c.name, paint(DIM, &why));
                }
                metas.push(RepoRefresh::Skipped {
                    repo: c.name.clone(),
                    skipped: why,
                });
                continue;
            }
        }
        if !ctx.json {
            eprintln!("{} {}", paint(BOLD, "refresh"), c.name);
        }
        match c.refresh_with(&clove_core::RefreshOptions { full: a.full }, r) {
            Ok(meta) => {
                c.spawn_spare_fill();
                if !ctx.json {
                    timing_bars(&meta.timings);
                    eprintln!(
                        "{} golden gen {} at {} ({})\n",
                        paint(GREEN, "●"),
                        meta.generation,
                        &meta.commit[..10],
                        secs(total_ms(&meta.timings))
                    );
                    warn_failed_warm(&meta);
                }
                metas.push(RepoRefresh::Golden {
                    repo: c.name.clone(),
                    golden: meta,
                });
            }
            Err(e) if a.all_repos => {
                failed = true;
                eprintln!("{} {}: {e:#}", paint(RED, "error:"), c.name);
                metas.push(RepoRefresh::Failed {
                    repo: c.name.clone(),
                    error: format!("{e:#}"),
                });
            }
            Err(e) => return Err(e),
        }
    }
    if ctx.json {
        if a.all_repos {
            output::emit(&metas)?;
        } else {
            // One repo: its golden meta, or null when skipped.
            match metas.first() {
                Some(RepoRefresh::Golden { golden, .. }) => output::emit(golden)?,
                _ => output::emit(&())?,
            }
        }
    }
    if failed {
        return Err(Reported.into());
    }
    Ok(())
}

/// `--cancel`: asks the running refresh to stop and waits a little for it.
fn cancel(ctx: &Ctx, a: &RefreshArgs) -> Result<()> {
    let mut out = vec![];
    for c in &ctx.targets(a.all_repos)? {
        let gen_now = c.current_generation().ok().flatten();
        let Some(p) = c.cancel_refresh()? else {
            if !ctx.json {
                eprintln!(
                    "{} {} {}",
                    paint(DIM, "·"),
                    c.name,
                    paint(DIM, "no refresh running")
                );
            }
            out.push(RefreshCancel {
                repo: c.name.clone(),
                cancelled: None,
                stopped: true,
            });
            continue;
        };
        if !ctx.json {
            eprintln!(
                "{} {}: cancelling {}",
                paint(BOLD, "refresh"),
                c.name,
                p.describe()
            );
        }
        let stopped = c.wait_refresh_stopped(std::time::Duration::from_secs(20));
        if !ctx.json {
            let image = match gen_now {
                Some(g) => format!("the golden image stays at gen {g}"),
                None => "no golden image was built".into(),
            };
            if stopped {
                eprintln!("{} cancelled; {image}", paint(GREEN, "●"));
            } else {
                eprintln!(
                    "{} asked it to stop; it is still finishing its step (pid {})",
                    paint(YELLOW, "!"),
                    p.pid
                );
            }
        }
        out.push(RefreshCancel {
            repo: c.name.clone(),
            cancelled: Some(p),
            stopped,
        });
    }
    if ctx.json {
        if a.all_repos {
            output::emit(&out)?;
        } else if let Some(one) = out.first() {
            output::emit(one)?;
        }
    }
    Ok(())
}

/// Detected nested projects whose warm failed: the image was built without them.
pub fn warn_failed_warm(meta: &clove_core::GoldenMeta) {
    if !meta.failed_steps.is_empty() {
        eprintln!(
            "{} built without {}: their warm failed {}\n",
            paint(YELLOW, "!"),
            meta.failed_steps.join(", "),
            paint(DIM, "(clove doctor)")
        );
    }
}
