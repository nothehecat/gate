use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// The `toml` block in a PR description.
#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Record {
    pub issue: String,
    pub source: Source,
    #[serde(flatten)]
    pub work: Work,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Check,
    User,
    Scout,
    Owner,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Work {
    Fix { checks: BTreeSet<String>, cause: Cause },
    Feature { checks: BTreeSet<String> },
    Refactor {},
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Cause {
    pub first_wrong_state: String,
    pub introduced_by: String,
    pub why_missed: WhyMissed,
    pub prevented_by: String,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WhyMissed {
    NoCheck,
    WeakCheck,
    CheckNotRun,
    WrongCheck,
}

impl Work {
    pub fn checks(&self) -> Option<&BTreeSet<String>> {
        match self {
            Self::Fix { checks, .. } | Self::Feature { checks } => Some(checks),
            Self::Refactor {} => None,
        }
    }
}

pub fn parse(pr_body: &str) -> Result<Record, String> {
    let body = pr_body.replace("\r\n", "\n");
    let mut blocks = body.split("```toml\n").skip(1);
    let (Some(block), None) = (blocks.next(), blocks.next()) else {
        return Err("the PR description needs exactly one ```toml block".to_owned());
    };
    let (text, _) = block.split_once("```").ok_or("the ```toml block is not closed")?;
    let record: Record = toml::from_str(text).map_err(|err| err.to_string())?;
    if record.issue.trim().is_empty() {
        return Err("`issue` is empty".to_owned());
    }
    if record.work.checks().is_some_and(|checks| checks.iter().all(|check| check.trim().is_empty())) {
        return Err("`checks` names no check".to_owned());
    }
    if let Work::Fix { checks, cause } = &record.work
        && !checks.contains(&cause.prevented_by)
    {
        return Err("`cause.prevented_by` must be one of `checks`".to_owned());
    }
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAUSE: &str = "[cause]\nfirst_wrong_state = \"a.rs:1\"\nintroduced_by = \"4f2c1a9\"\nwhy_missed = \"no_check\"\nprevented_by = \"adds\"\n";

    fn body(kind: &str, checks: &str, cause: &str) -> String {
        format!("Hello\n```toml\nissue = \"ACC-41\"\nsource = \"user\"\nkind = \"{kind}\"\n{checks}\n{cause}```\nBye")
    }

    #[test]
    fn accepts_each_kind_of_work() {
        for text in [body("fix", "checks = [\"adds\"]", CAUSE), body("feature", "checks = [\"adds\"]", ""), body("refactor", "", "")] {
            assert!(parse(&text).is_ok(), "{:?}", parse(&text));
        }
        assert!(parse(&body("refactor", "", "").replace('\n', "\r\n")).is_ok(), "GitHub sends CRLF");
    }

    #[test]
    fn refuses_a_record_that_leaves_something_out_or_makes_something_up() {
        for text in [
            String::new(),
            body("refactor", "", "") + &body("refactor", "", ""),
            body("fix", "checks = [\"adds\"]", ""),
            body("fix", "checks = [\"other\"]", CAUSE),
            body("feature", "checks = [\"adds\"]", CAUSE),
            body("feature", "", ""),
            body("feature", "checks = []", ""),
            body("feature", "checks = [\" \"]", ""),
            body("refactor", "checks = [\"adds\"]", ""),
            body("chore", "", ""),
            body("refactor", "trusted = true", ""),
        ] {
            assert!(parse(&text).is_err(), "{text}");
        }
    }
}
