use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use crate::clock;
use crate::core::config::{self, Config};
use crate::core::decide::{Decision, Facts, Proof, Refactor, decide};
use crate::core::record::{self, Cause, Record, Work};
use crate::io::git::Repo;
use crate::io::shell;

pub(crate) const RUNS: usize = 3;
const NO_SUCH_CHECK: &str = "no_check_has_this_name";
const RULE_FILES: [&str; 2] = ["factory.toml", ".github"];

/// The evidence record. Only the gate writes it.
#[derive(Debug, Serialize)]
pub struct Evidence {
    pub old: String,
    pub new: String,
    pub issue: Option<String>,
    pub facts: Option<Facts>,
    #[serde(flatten)]
    pub decision: Decision,
}

pub fn judge(repo: &Path, base: &str, head: &str, pr_body: &str) -> Result<Evidence> {
    let started = clock::now();
    let repo = Repo::new(repo);
    let (base, new) = (repo.commit(base)?, repo.commit(head)?);
    let old = repo.merge_base(&base, &new)?;
    let config = config::parse(&repo.file(&base, "factory.toml")?).context("factory.toml on the base commit")?;
    let record = match record::parse(pr_body) {
        Ok(record) => record,
        Err(problem) => {
            let decision = Decision::Refuse { reasons: vec![format!("work record: {problem}")] };
            return Ok(Evidence { old, new, issue: None, facts: None, decision });
        }
    };
    let facts = gather(&repo, &config, &record, (&old, &new), started)?;
    let decision = decide(&facts);
    Ok(Evidence { old, new, issue: Some(record.issue), facts: Some(facts), decision })
}

fn gather(repo: &Repo, config: &Config, record: &Record, (old, new): (&str, &str), started: Instant) -> Result<Facts> {
    let deadline = started + Duration::from_secs(config.budget_seconds.gate);
    let tmp = tempfile::tempdir()?;
    let after = repo.copy_at(new, &tmp.path().join("new"))?;
    set_up(&after, config, deadline)?;

    let check = shell::run(after.path(), &config.check, None, deadline)?;
    let e2e = config.e2e.as_deref().map(|e2e| shell::run(after.path(), e2e, None, deadline)).transpose()?;

    let mut refactor = None;
    let mut proofs = BTreeMap::new();
    let mut missing_checks = vec![];
    if let Some(checks) = record.work.checks() {
        ensure!(
            !shell::run(after.path(), &config.one_check, Some(("CHECK", NO_SUCH_CHECK)), deadline)?.passed,
            "`one_check` passes for a check that does not exist, so it cannot prove anything"
        );
        let before = repo.copy_at(old, &tmp.path().join("old"))?;
        set_up(&before, config, deadline)?;
        before.take_files(new, &repo.changed(old, new, "AM", &paths(&config.check_files))?)?;
        for name in checks {
            if !repo.mentions(new, name, &paths(&config.check_files)) {
                missing_checks.push(name.clone());
                continue;
            }
            let runs = |copy: &Repo| -> Result<Vec<bool>> {
                (0..RUNS).map(|_| Ok(shell::run(copy.path(), &config.one_check, Some(("CHECK", name)), deadline)?.passed)).collect()
            };
            proofs.insert(name.clone(), Proof { old: runs(&before)?, new: runs(&after)? });
        }
    } else {
        refactor = Some(compare(repo, config, (old, new), &after, &tmp.path().join("old"), deadline)?);
    }

    let rule_files: Vec<_> = RULE_FILES.into_iter().chain(paths(&config.rule_files)).collect();
    let mut loosened: BTreeSet<String> = repo.changed(old, new, "ACDMT", &rule_files)?.into_iter().collect();
    for file in repo.changed(old, new, "ACDMT", &["."])? {
        if is_protected_boundary(&file) {
            loosened.insert(file);
        }
    }
    for file in repo.changed(old, new, "ACDMT", &paths(&config.check_files))? {
        if repo.loses_lines(old, new, &file)? {
            loosened.insert(file);
        }
    }
    Ok(Facts {
        proofs,
        missing_checks,
        check,
        e2e,
        seconds: clock::now().duration_since(started).as_secs(),
        check_budget: config.budget_seconds.check,
        gate_budget: config.budget_seconds.gate,
        cause_problem: cause_problem(repo, &record.work, old),
        refactor,
        loosened: loosened.into_iter().collect(),
        looks: repo.changed(old, new, "ACDMT", &paths(&config.look_files))?,
    })
}

fn is_protected_boundary(file: &str) -> bool {
    !file.contains('/') || file.ends_with("/AGENTS.md")
}

fn compare(repo: &Repo, config: &Config, (old, new): (&str, &str), after: &Repo, dir: &Path, deadline: Instant) -> Result<Refactor> {
    let Some(compare) = &config.compare else {
        return Ok(Refactor::NotCompared);
    };
    let before = repo.copy_at(old, dir)?;
    set_up(&before, config, deadline)?;
    let outputs = |copy: &Repo| -> Result<Vec<_>> { (0..RUNS).map(|_| shell::output(copy.path(), &compare.run, deadline)).collect() };
    let result = Refactor::compare(&outputs(&before)?, &outputs(after)?);
    let covered = repo.changed(old, new, "ACDMT", &paths(&compare.covers))?;
    let mut files = repo.changed(old, new, "ACDMT", &["."])?;
    files.retain(|file| !covered.contains(file));
    Ok(if matches!(result, Refactor::Same) && !files.is_empty() { Refactor::Uncovered { files } } else { result })
}

pub(crate) fn set_up(copy: &Repo, config: &Config, deadline: Instant) -> Result<()> {
    if let Some(setup) = &config.setup {
        ensure!(shell::run(copy.path(), setup, None, deadline)?.passed, "`setup` failed: {setup}");
    }
    Ok(())
}

fn cause_problem(repo: &Repo, work: &Work, old: &str) -> Option<String> {
    let Work::Fix { cause: Cause { first_wrong_state, introduced_by, .. }, .. } = work else {
        return None;
    };
    let real_line = first_wrong_state.rsplit_once(':').is_some_and(|(file, line)| {
        let lines = repo.file(old, file).map(|text| text.lines().count()).unwrap_or_default();
        line.parse::<usize>().is_ok_and(|line| (1..=lines).contains(&line))
    });
    if !real_line {
        return Some(format!("`cause.first_wrong_state` is not a line in the old code: {first_wrong_state}"));
    }
    let real_commit = repo.commit(introduced_by).is_ok_and(|commit| repo.contains(&commit, old));
    (!real_commit).then(|| format!("`cause.introduced_by` is not a commit in the old code: {introduced_by}"))
}

fn paths(files: &BTreeSet<String>) -> Vec<&str> {
    files.iter().map(String::as_str).collect()
}
