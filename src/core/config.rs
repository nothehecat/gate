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
    /// Files that set the rules, such as a lint config. `factory.toml` and `.github` always count.
    #[serde(default)]
    pub rule_files: BTreeSet<String>,
    #[serde(default)]
    pub look_files: BTreeSet<String>,
    pub budget_seconds: Budget,
    pub breaker: Option<Breaker>,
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
