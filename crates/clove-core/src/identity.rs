//! A clone's identity: the `CLOVE_*` variables every command clove runs in
//! it gets, and the port slot that keeps clones' dev servers apart.

use crate::git;
use crate::repo::Clove;
use crate::util::{FileLock, write_atomic};
use anyhow::Result;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// `CLOVE_PORT_OFFSET` is the clone's slot times this.
pub const PORT_STRIDE: u32 = 10;

/// Set only for a clone; cleared from what clove inherits, so a command
/// started from a clone's shell can't pass them on to another one or the golden image.
pub const CLONE_VARS: &[&str] = &["CLOVE_CLONE", "CLOVE_BRANCH", "CLOVE_PORT_OFFSET"];

/// Inside a clone's state dir: its port slot, kept for the clone's lifetime.
const SLOT_FILE: &str = "slot";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Identity {
    pub clone: String,
    pub path: PathBuf,
    pub repo: String,
    pub branch: Option<String>,
    /// Lowest free among live clones when first asked, from 1: the main
    /// checkout keeps offset 0.
    pub slot: u32,
    pub port_offset: u32,
}

/// `export K='v'` lines, for `eval "$(clove env)"` in sh, bash, zsh and fish.
pub fn exports(env: &BTreeMap<String, String>) -> String {
    env.iter()
        .map(|(k, v)| format!("export {k}='{}'\n", v.replace('\'', r"'\''")))
        .collect()
}

pub(crate) fn lowest_free(taken: &BTreeSet<u32>) -> u32 {
    (1..).find(|n| !taken.contains(n)).unwrap_or(1)
}

impl Clove {
    /// The clone's port slot, allocated on first use: at creation for new
    /// clones, on the next mount or command for older ones.
    pub fn port_slot(&self, name: &str) -> Result<u32> {
        if let Some(s) = self.saved_slot(name) {
            return Ok(s);
        }
        std::fs::create_dir_all(self.layout().clones_dir())?;
        let _lock = FileLock::acquire(&self.state.join("slots.lock"))?;
        if let Some(s) = self.saved_slot(name) {
            return Ok(s);
        }
        let mut taken = BTreeSet::new();
        if let Ok(rd) = std::fs::read_dir(self.layout().clones_dir()) {
            for e in rd.flatten() {
                if let Some(s) = read_slot(&e.path()) {
                    taken.insert(s);
                }
            }
        }
        let slot = lowest_free(&taken);
        write_atomic(&self.clone_dir(name).join(SLOT_FILE), slot.to_string().as_bytes())?;
        Ok(slot)
    }

    pub fn saved_slot(&self, name: &str) -> Option<u32> {
        read_slot(&self.clone_dir(name))
    }

    pub fn identity(&self, name: &str) -> Result<Identity> {
        let meta = self.clone_meta(name)?.ok_or_else(|| self.no_clone(name))?;
        let slot = self.port_slot(name)?;
        Ok(Identity {
            clone: name.to_string(),
            branch: git::current_branch(&meta.path).or(meta.branch),
            path: meta.path,
            repo: self.name.clone(),
            slot,
            port_offset: slot * PORT_STRIDE,
        })
    }

    /// What every command clove runs in a clone gets: [`Clove::step_env`]
    /// plus the clone's identity.
    pub fn clone_env(&self, wt: &Path, name: &str) -> BTreeMap<String, String> {
        let mut env = self.step_env(wt, name);
        env.insert("CLOVE_CLONE".into(), name.into());
        env.insert("CLOVE_BRANCH".into(), git::current_branch(wt).unwrap_or_default());
        if let Ok(slot) = self.port_slot(name) {
            env.insert("CLOVE_PORT_OFFSET".into(), (slot * PORT_STRIDE).to_string());
        }
        env
    }
}

fn read_slot(dir: &Path) -> Option<u32> {
    std::fs::read_to_string(dir.join(SLOT_FILE))
        .ok()?
        .trim()
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lowest_free_slot_skips_the_main_checkout() {
        assert_eq!(lowest_free(&BTreeSet::new()), 1);
        assert_eq!(lowest_free(&[1, 2, 4].into()), 3);
        assert_eq!(lowest_free(&[2, 3].into()), 1);
    }

    #[test]
    fn exports_quote_for_the_shell() {
        let env = [
            ("CLOVE_CLONE".to_string(), "feat-x".to_string()),
            ("CLOVE_PATH".to_string(), "/a b/it's".to_string()),
        ]
        .into();
        assert_eq!(
            exports(&env),
            "export CLOVE_CLONE='feat-x'\nexport CLOVE_PATH='/a b/it'\\''s'\n"
        );
    }
}
