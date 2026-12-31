use std::collections::BTreeSet;

use serde::Deserialize;

/// `factory.toml`. The gate reads it from the base commit, never from the PR.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub setup: Option<String>,
    pub check: String,
    pub e2e: Option<String>,
    /// Runs the single check named by the `CHECK` environment variable.
    pub one_check: String,
    pub check_files: BTreeSet<String>,
    /// Files that set the rules, such as a lint config. `factory.toml`, `.github`, top-level files, and `AGENTS.md` always count.
    #[serde(default)]
    pub rule_files: BTreeSet<String>,
    #[serde(default)]
    pub look_files: BTreeSet<String>,
    pub budget_seconds: Budget,
    pub breaker: Option<Breaker>,
    pub compare: Option<Compare>,
}

/// Lets a refactor prove itself: `run` must print the same bytes on the old and the new code.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compare {
    /// Runs the code on fixed inputs and prints every result.
    pub run: String,
    /// The files whose behaviour `run` shows. A refactor that touches any other file needs the owner.
    pub covers: BTreeSet<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Breaker {
    /// The one file the breaker may write.
    pub file: String,
    /// Compiles the checks without running them, so a test that does not compile is not a finding.
    pub builds: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    pub check: u64,
    pub gate: u64,
}

pub fn parse(text: &str) -> Result<Config, toml::de::Error> {
    toml::from_str(text)
}
