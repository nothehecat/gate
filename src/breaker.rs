use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use crate::clock;
use crate::core::config;
use crate::gate::{RUNS, set_up};
use crate::io::git::Repo;
use crate::io::shell;

const AGENT: &str = r#"agy --print "$PROMPT" --model gemini-4-neon-high --mode accept-edits --sandbox --new-project"#;
const AGENT_TIME: Duration = Duration::from_mins(15);
const CHECK: &str = "breaks";

#[derive(Debug, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Attack {
    /// The test fails on the change every time, so the builder must answer it.
    Broken { test: String },
    /// The agent's test does not compile, passes, or changes its answer.
    Unproven { test: String, reason: &'static str },
    NothingFound,
}

pub fn attack(repo: &Path, base: &str, head: &str) -> Result<Attack> {
    let repo = Repo::new(repo);
    let (base, new) = (repo.commit(base)?, repo.commit(head)?);
    let old = repo.merge_base(&base, &new)?;
    let config = config::parse(&repo.file(&base, "factory.toml")?).context("factory.toml on the base commit")?;
    let breaker = config.breaker.as_ref().context("factory.toml has no [breaker]")?;
    ensure!(repo.file(&new, &breaker.file).is_err(), "{} exists already: rename the last finding first", breaker.file);

    let tmp = tempfile::tempdir()?;
    let desk = repo.copy_at(&new, &tmp.path().join("desk"))?;
    let prompt = include_str!("breaker.txt").replace("{file}", &breaker.file) + &repo.diff(&old, &new)?;
    let agent = shell::run(desk.path(), AGENT, Some(("PROMPT", &prompt)), clock::now() + AGENT_TIME)?;
    ensure!(agent.passed, "the breaker agent failed or ran out of time");
    let written = desk.path().join(&breaker.file);
    if !written.exists() {
        return Ok(Attack::NothingFound);
    }
    let test = fs::read_to_string(written)?;

    let clean = repo.copy_at(&new, &tmp.path().join("clean"))?;
    let deadline = clock::now() + Duration::from_secs(config.budget_seconds.gate);
    set_up(&clean, &config, deadline)?;
    let target = clean.path().join(&breaker.file);
    fs::create_dir_all(target.parent().context("the breaker file has no folder")?)?;
    fs::write(target, &test)?;
    let builds = shell::run(clean.path(), &breaker.builds, None, deadline)?.passed;
    ensure!(clock::now() < deadline, "`builds` ran out of time");
    if !builds {
        return Ok(Attack::Unproven { test, reason: "it does not compile" });
    }
    for _ in 0..RUNS {
        if shell::run(clean.path(), &config.one_check, Some(("CHECK", CHECK)), deadline)?.passed {
            return Ok(Attack::Unproven { test, reason: "it passes on the change" });
        }
    }
    ensure!(clock::now() < deadline, "the test ran out of time");
    Ok(Attack::Broken { test })
}
