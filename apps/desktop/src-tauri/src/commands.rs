//! Tauri commands. clove's own commands go through [`call`] to
//! `clove_api::dispatch`; the rest act on this computer: opening apps and
//! terminals, the clipboard. Blocking work runs on the blocking pool so the
//! webview never waits on the main thread.

use clove_api::{CmdError, Sink};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

pub type CmdResult<T> = Result<T, CmdError>;

/// Runs blocking work off the async runtime and flattens the error for the frontend.
pub async fn block<T: Send + 'static>(
    f: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
        .map_err(CmdError::from)
}

/// clove's events (op progress, repo changes, conversation appends) go to every window.
pub struct WindowSink(pub AppHandle);

impl Sink for WindowSink {
    fn emit(&self, event: &str, payload: Value) {
        let _ = self.0.emit(event, payload);
    }
}

/// One of clove's commands (see `clove_api::COMMANDS`).
#[tauri::command]
pub async fn call(app: AppHandle, cmd: String, args: Value) -> Result<Value, CmdError> {
    tauri::async_runtime::spawn_blocking(move || run(&app, &cmd, args))
        .await
        .map_err(|e| CmdError::from(e.to_string()))?
}

pub fn run(app: &AppHandle, cmd: &str, args: Value) -> Result<Value, CmdError> {
    let sink: Arc<dyn Sink> = Arc::new(WindowSink(app.clone()));
    clove_api::dispatch(cmd, args, &sink)
}

fn run_as<T: serde::de::DeserializeOwned>(app: &AppHandle, cmd: &str, args: Value) -> anyhow::Result<T> {
    let v = run(app, cmd, args).map_err(|e| anyhow::anyhow!(e.message))?;
    Ok(serde_json::from_value(v)?)
}

#[tauri::command]
pub async fn installed_apps() -> CmdResult<Vec<String>> {
    block(|| Ok(clove_core::open_with::installed())).await
}

/// Opens a web link in the default browser. Only http(s): links come from
/// agent logs, so other schemes (file:, app handlers) are refused.
#[tauri::command]
pub async fn open_url(url: String) -> CmdResult<()> {
    block(move || {
        let lower = url.to_ascii_lowercase();
        if !(lower.starts_with("https://") || lower.starts_with("http://")) {
            anyhow::bail!("not a web link: {url}");
        }
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        clove_core::util::output(Command::new(opener).arg(&url))?;
        Ok(())
    })
    .await
}

/// Opens a folder in an editor, a terminal, or the file manager (`finder`).
#[tauri::command]
pub async fn open_in(path: PathBuf, app: String) -> CmdResult<()> {
    block(move || clove_core::open_with::open(&path, &app)).await
}

fn write_script(name: &str, body: &str) -> anyhow::Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("clove-scripts-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let path = dir.join(format!("{safe}.command"));
    std::fs::write(&path, body)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    Ok(path)
}

/// Single-quotes a word for a POSIX shell.
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn login_shell() -> &'static str {
    if cfg!(target_os = "macos") {
        "/bin/zsh"
    } else {
        "/bin/sh"
    }
}

#[derive(serde::Deserialize)]
struct ResolvePlan {
    cwd: PathBuf,
    resolver: String,
    prompt: String,
}

/// Opens the user's terminal in a clone stopped on conflicts, with the
/// resolver (`update.resolver`) started there with clove's prompt. Runs
/// through the login shell, so the resolver is found on the user's PATH.
#[tauri::command]
pub async fn resolve_in_terminal(
    app: AppHandle,
    root: PathBuf,
    name: String,
    terminal: String,
) -> CmdResult<()> {
    block(move || {
        let plan: ResolvePlan = run_as(
            &app,
            "resolve_plan",
            serde_json::json!({ "root": root, "name": name }),
        )?;
        let q = |p: &Path| sh_quote(&p.to_string_lossy());
        let prompt_file = write_script(&format!("{name}-prompt"), &plan.prompt)?;
        let script = format!(
            "#!/bin/sh\ncd {} || exit 1\nexec \"${{SHELL:-{}}}\" -ilc '{} \"$(cat \"$0\")\"' {}\n",
            q(&plan.cwd),
            login_shell(),
            plan.resolver.replace('\'', r"'\''"),
            q(&prompt_file)
        );
        let path = write_script(&format!("resolve-{name}"), &script)?;
        clove_core::open_with::run_in_terminal(&terminal, &plan.cwd, &path)
    })
    .await
}

#[cfg(target_os = "macos")]
#[tauri::command]
pub async fn copy_text(text: String) -> CmdResult<()> {
    block(move || {
        use std::io::Write;
        let mut child = Command::new("pbcopy")
            .stdin(std::process::Stdio::piped())
            .spawn()?;
        child
            .stdin
            .take()
            .ok_or_else(|| anyhow::anyhow!("pbcopy stdin"))?
            .write_all(text.as_bytes())?;
        child.wait()?;
        Ok(())
    })
    .await
}

/// Linux has no one clipboard command (X11 or Wayland), so the app holds the
/// clipboard itself, which works under both.
#[cfg(not(target_os = "macos"))]
#[tauri::command]
pub fn copy_text(app: tauri::AppHandle, text: String) -> CmdResult<()> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    Ok(app.clipboard().write_text(text).map_err(|e| e.to_string())?)
}

/// Opens a config file in the default text editor (`xdg-open` on Linux),
/// creating it from the shared template first so CLI, TUI and app start from
/// the same file.
#[tauri::command]
pub async fn edit_config(path: PathBuf) -> CmdResult<()> {
    block(move || {
        clove_core::config::ensure_file(&path)?;
        if cfg!(target_os = "macos") {
            clove_core::util::output(Command::new("open").arg("-t").arg(&path))?;
            Ok(())
        } else {
            clove_core::open_with::open_default(&path)
        }
    })
    .await
}

#[derive(serde::Deserialize)]
struct ResumePlan {
    cwd: PathBuf,
    command: String,
    shell: String,
}

/// Rejoins a session in the user's terminal: its agent's resume command in
/// the folder it ran in, through the login shell so the agent is on PATH.
#[tauri::command]
pub async fn resume_session(app: AppHandle, id: String, terminal: String) -> CmdResult<String> {
    block(move || {
        let plan: ResumePlan = run_as(&app, "resume_plan", serde_json::json!({ "id": id }))?;
        let path = write_script(&format!("resume-{id}"), &resume_script(&plan.cwd, &plan.command))?;
        clove_core::open_with::run_in_terminal(&terminal, &plan.cwd, &path)?;
        Ok(plan.shell)
    })
    .await
}

/// The script a terminal runs to resume: cd, then the agent via the login shell.
fn resume_script(cwd: &Path, cmd: &str) -> String {
    format!(
        "#!/bin/sh\ncd {} || exit 1\nexec \"${{SHELL:-{}}}\" -ilc {}\n",
        sh_quote(&cwd.to_string_lossy()),
        login_shell(),
        sh_quote(cmd)
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_script_cds_then_runs_the_agent_in_a_login_shell() {
        let s = super::resume_script("/w/it's here".as_ref(), "claude --resume s-1");
        assert!(s.contains(r"cd '/w/it'\''s here' || exit 1"), "{s}");
        assert!(s.contains("-ilc 'claude --resume s-1'"), "{s}");
    }
}
