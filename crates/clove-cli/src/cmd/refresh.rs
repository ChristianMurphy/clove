use super::prune::after_prune;
use super::service::heal_service;
use crate::args::RefreshArgs;
use crate::ctx::{Ctx, Reported};
use crate::output::{self, RepoRefresh};
use crate::render::*;
use anstream::eprintln;
use anyhow::Result;

pub fn refresh(ctx: &Ctx, a: &RefreshArgs) -> Result<()> {
    if a.all_repos {
        heal_service();
    }
    let r = ctx.reporter();
    let mut metas = vec![];
    let mut failed = false;
    for c in &ctx.targets(a.all_repos)? {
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
