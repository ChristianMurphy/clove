use crate::args::Cli;
use crate::render::TermReporter;
use anyhow::Result;
use clove_core::{Clove, Reporter, Silent};
use std::io::IsTerminal;
use std::path::PathBuf;

pub struct Ctx {
    pub dir: Option<PathBuf>,
    pub json: bool,
    pub verbose: bool,
    reporter: TermReporter,
}

impl Ctx {
    pub fn new(cli: &Cli) -> Self {
        Self {
            dir: cli.dir.clone(),
            json: cli.json,
            verbose: cli.verbose,
            reporter: TermReporter::new(cli.verbose),
        }
    }

    /// Step progress on stderr; nothing with --json.
    pub fn reporter(&self) -> &dyn Reporter {
        if self.json { &Silent } else { &self.reporter }
    }

    /// `-C <dir>`, or the current directory.
    pub fn dir(&self) -> Result<PathBuf> {
        Ok(match &self.dir {
            Some(d) => d.clone(),
            None => std::env::current_dir()?,
        })
    }

    pub fn repo(&self) -> Result<Clove> {
        Clove::discover(&self.dir()?)
    }

    /// Every repo clove knows that still opens, or just this one.
    pub fn targets(&self, all_repos: bool) -> Result<Vec<Clove>> {
        if !all_repos {
            return Ok(vec![self.repo()?]);
        }
        Ok(clove_core::known_repos()
            .into_iter()
            .filter_map(|r| Clove::open(&r.root).ok())
            .collect())
    }

    /// A person at a terminal who can answer a prompt.
    pub fn interactive(&self) -> bool {
        !self.json && tty()
    }
}

/// stdin and stderr are terminals: stdout may be captured, as in `cd "$(clove ...)"`.
pub fn tty() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

/// The command already said what went wrong (or printed its JSON, failures
/// included): exit 1 without another message.
#[derive(Debug)]
pub struct Reported;

impl std::fmt::Display for Reported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("failed")
    }
}

impl std::error::Error for Reported {}
