//! Agent worktree hooks. Progress goes to stderr; stdout carries the
//! protocol response, so it ignores --json and keeps its own format.

use crate::args::{HookAction, HookArgs};
use crate::output;
use crate::render::*;
use anstream::{eprintln, println};
use anyhow::{Context, Result, bail};
use clove_core::opencode::{self, managed_repo};
use clove_core::{Clove, NewOptions, RemoveOptions, git};
use std::path::{Path, PathBuf};

const CLAUDE_HOOKS: &str = r#"{
  "hooks": {
    "WorktreeCreate": [
      { "hooks": [{ "type": "command", "command": "clove hook worktree-create" }] }
    ],
    "WorktreeRemove": [
      { "hooks": [{ "type": "command", "command": "clove hook worktree-remove" }] }
    ]
  }
}"#;

fn read_input() -> Result<serde_json::Value> {
    let mut buf = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut buf)?;
    serde_json::from_str(&buf).context("hook input is not JSON")
}

fn required(input: &serde_json::Value, key: &str) -> Result<PathBuf> {
    input[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .with_context(|| format!("hook input requires a non-empty {key}"))
}

pub fn hook(a: &HookArgs) -> Result<()> {
    let r = TermReporter::new(false);
    match &a.action {
        HookAction::Claude => {
            println!("{CLAUDE_HOOKS}");
            eprintln!(
                "{}",
                paint(
                    DIM,
                    "merge into ~/.claude/settings.json (or .claude/settings.json in a repo); \
                     `claude --worktree <name>` and subagent worktrees then become clove clones"
                )
            );
        }
        HookAction::Opencode | HookAction::Pi => {
            let (body, location) = match a.action {
                HookAction::Opencode => (
                    clove_core::agents::OPENCODE_PLUGIN,
                    "~/.config/opencode/plugins/clove.js (or .opencode/plugins/clove.js in a repo)",
                ),
                _ => (
                    clove_core::agents::PI_EXTENSION,
                    "~/.pi/agent/extensions/clove.js (or .pi/extensions/clove.js in a repo)",
                ),
            };
            print!("{body}");
            eprintln!(
                "{}",
                paint(DIM, format!("save to {location}, or run `clove agents install`"))
            );
        }
        HookAction::WorktreeCreate => {
            let input = read_input()?;
            let name = input["name"].as_str().context("hook input has no name")?;
            let cwd = input["cwd"]
                .as_str()
                .map(PathBuf::from)
                .unwrap_or(std::env::current_dir()?);
            // Claude Code has no fallback once this hook exists, so repos
            // clove doesn't manage get what Claude would have made.
            let Some(c) = managed_repo(&cwd) else {
                println!("{}", plain_worktree_add(&cwd, name)?.display());
                return Ok(());
            };
            let opts = NewOptions {
                branch: Some(name.to_string()),
                ..Default::default()
            };
            let info = c.new_clone(&opts, &r)?;
            c.spawn_spare_fill();
            println!("{}", info.path.display());
        }
        HookAction::WorktreeRemove => {
            let input = read_input()?;
            let path = PathBuf::from(
                input["worktree_path"]
                    .as_str()
                    .context("hook input has no worktree_path")?,
            );
            let c = Clove::discover(&path)
                .or_else(|_| Clove::discover(&input["cwd"].as_str().map(PathBuf::from).unwrap_or_default()));
            let clone = c
                .as_ref()
                .ok()
                .and_then(|c| Some((c, c.resolve(&path.to_string_lossy()).ok()?)));
            let Some((c, name)) = clone else {
                return plain_worktree_remove(&path);
            };
            // Keeps the branch when it has commits its base does not.
            let opts = RemoveOptions {
                force: false,
                delete_branch: true,
                branch_merged: false,
                unlock: false,
                by: clove_core::history::By::ClaudeHook,
                reason: None,
            };
            c.remove(&name, &opts, &r)?;
        }
        HookAction::Check { dir } => {
            let dir = match dir {
                Some(dir) => dir.clone(),
                None => std::env::current_dir()?,
            };
            let c = managed_repo(&dir);
            output::emit_line(&output::HookCheck {
                managed: c.is_some(),
                root: c.as_ref().map(|c| c.root.as_path()),
            })?;
        }
        HookAction::OpencodeWorktreeCreate => {
            let input = read_input()?;
            let source = required(&input, "sourceDirectory")?;
            let directory = required(&input, "directory")?;
            let branch = match &input["branch"] {
                serde_json::Value::Null => None,
                serde_json::Value::String(s) => Some(s.as_str()).filter(|s| !s.is_empty()),
                _ => bail!("hook input branch must be a starting ref string"),
            };
            let request_id = match &input["requestId"] {
                serde_json::Value::Null => None,
                v => Some(v.as_str().context("hook input requestId must be a string")?),
            };
            let c = Clove::discover(&source)?;
            let directory = opencode::create_worktree_in(&c, &source, &directory, branch, request_id, &r)?;
            c.spawn_spare_fill();
            output::emit_line(&output::Directory {
                directory: &directory,
            })?;
        }
        HookAction::OpencodeWorktreeRemove => {
            let input = read_input()?;
            let path = required(&input, "directory")?;
            let project = required(&input, "projectDirectory")?;
            let force = input["force"].as_bool().unwrap_or(false);
            opencode::remove_worktree(&project, &path, force, &r)?;
        }
        HookAction::OpencodeWorktreeAbort => {
            let input = read_input()?;
            let project = required(&input, "projectDirectory")?;
            let id = input["requestId"]
                .as_str()
                .context("hook input requestId must be a string")?;
            let c = Clove::discover(&project)?;
            c.require_record()?;
            c.abort_clone_by_request(id, clove_core::history::By::OpencodeHook, &r)?;
        }
        HookAction::OpencodeWorktreeList => {
            let input = read_input()?;
            let source = required(&input, "sourceDirectory")?;
            output::emit_line(&opencode::list_worktrees(&source)?)?;
        }
    }
    Ok(())
}

/// Claude Code's own worktree: `.claude/worktrees/<name>` at the repo root,
/// on a new `worktree-<name>` branch from the remote default branch (local
/// HEAD when there is none).
fn plain_worktree_add(cwd: &Path, name: &str) -> Result<PathBuf> {
    let top = PathBuf::from(git::out(cwd, &["rev-parse", "--show-toplevel"])?.trim());
    let path = top.join(".claude").join("worktrees").join(name);
    let branch = format!("worktree-{name}");
    let base = git::out(
        &top,
        &["rev-parse", "--verify", "--quiet", "refs/remotes/origin/HEAD"],
    )
    .map(|_| "origin/HEAD".to_string())
    .unwrap_or_else(|_| "HEAD".into());
    let p = path.to_string_lossy().to_string();
    git::run_ok(&top, &["worktree", "add", "-b", &branch, &p, &base]).context("git worktree add")?;
    Ok(path)
}

/// Removes a worktree clove didn't make, as Claude Code would: never forced,
/// so uncommitted changes stop it. The branch stays.
fn plain_worktree_remove(path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let path = path.canonicalize()?;
    let mut cmd = git::cmd(&path);
    cmd.args(["worktree", "remove"]);
    clove_core::util::output(cmd.arg("--").arg(&path)).context("git worktree remove")?;
    Ok(())
}
