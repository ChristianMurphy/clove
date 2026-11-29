//! The operations on a repo and its clones, one module per verb:
//! `golden` (init, refresh, fetch, deinit), `create` (new), `setup`,
//! `registration` (git worktree admin dirs), `teardown`, `remove`, `mount`, `status`
//! (info, list, freshness) and `gc`. Fork, rewind and rename live in
//! `checkpoint` and `rename`; the spare in `spare`.
//!
//! Layout under `~/.clove/repos/<id>/`:
//!   repo.json                 RepoRecord
//!   golden/current -> gen-N   symlink, swapped atomically by refresh
//!   golden/gen-N/             image + HEAD + index + meta.json (one snapshot)
//!   clones/<name>/            image (clonefile of a golden image) + meta.json
//!   mnt/golden                golden mount point (only while warming)
//! Clones mount at `<clone_root>/<name>` and the worktree is `<mount>/<repo>`.
//! On Linux the images live in one btrfs pool per repo instead (see backend).

use crate::repo::Clove;
use crate::util::FileLock;
use anyhow::Result;

mod create;
mod gc;
mod golden;
mod mount;
mod registration;
mod remove;
mod setup;
mod status;
mod teardown;
#[cfg(test)]
mod tests;

pub(crate) use create::CREATING_LOCK;
pub use create::NewOptions;
pub use golden::RefreshOptions;
pub(crate) use mount::stop_daemons;
pub(crate) use registration::{admin_registration_matches, drop_admin_registration, lock_reason};
pub(crate) use remove::kept_branch;
pub use remove::{PENDING_FILE, Removal, RemoveOptions};
pub use status::{BranchCandidate, Freshness, GoldenStatus, RepoStatus, RepoSummary};
pub use teardown::Teardown;

impl Clove {
    pub(crate) fn lock(&self) -> Result<FileLock> {
        std::fs::create_dir_all(&self.state)?;
        FileLock::acquire(&self.lock_path())
    }
}
