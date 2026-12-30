use std::collections::BTreeMap;

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Facts {
    pub proofs: BTreeMap<String, Proof>,
    pub missing_checks: Vec<String>,
    pub check: Run,
    pub e2e: Option<Run>,
    pub seconds: u64,
    pub check_budget: u64,
    pub gate_budget: u64,
    pub cause_problem: Option<String>,
    /// Only for a refactor.
    pub refactor: Option<Refactor>,
    pub loosened: Vec<String>,
    pub looks: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Proof {
    pub old: Vec<bool>,
    pub new: Vec<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "comparison", rename_all = "snake_case")]
pub enum Refactor {
    /// There is no `compare`, or it fails or prints nothing on the old code.
    NotCompared,
    /// `compare` does not cover these changed files.
    Uncovered { files: Vec<String> },
    Flaky,
    Different,
    Same,
}

impl Refactor {
    /// Reads the outputs of repeated runs. `None` is a run that failed.
    pub fn compare(old: &[Option<Vec<u8>>], new: &[Option<Vec<u8>>]) -> Self {
        let steady = |runs: &[Option<Vec<u8>>]| runs.windows(2).all(|pair| pair.first() == pair.last());
        if !steady(old) || !steady(new) {
            return Self::Flaky;
        }
        match (old.first(), new.first()) {
            (Some(Some(old)), Some(new)) if !old.is_empty() => {
                if new.as_ref() == Some(old) { Self::Same } else { Self::Different }
            }
            _ => Self::NotCompared,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Run {
    pub passed: bool,
    pub seconds: u64,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "decision", rename_all = "lowercase")]
pub enum Decision {
    Merge,
    Owner { reasons: Vec<String> },
    Refuse { reasons: Vec<String> },
}

pub fn decide(facts: &Facts) -> Decision {
    let refusals = refusals(facts);
    if !refusals.is_empty() {
        return Decision::Refuse { reasons: refusals };
    }
    let looks = facts.looks.iter().map(|file| format!("{file} changes how the product looks or reads"));
    let loosened = facts.loosened.iter().map(|file| format!("{file} may loosen a rule"));
    let refactor = match &facts.refactor {
        Some(Refactor::NotCompared) => Some("the refactor has no comparison, so nothing proves that it keeps the behaviour".to_owned()),
        Some(Refactor::Uncovered { files }) => Some(format!("the refactor touches files that `compare` does not cover: {}", files.join(", "))),
        Some(Refactor::Flaky | Refactor::Different | Refactor::Same) | None => None,
    };
    let reasons: Vec<_> = refactor.into_iter().chain(loosened).chain(looks).collect();
    if reasons.is_empty() { Decision::Merge } else { Decision::Owner { reasons } }
}

fn refusals(facts: &Facts) -> Vec<String> {
    let mut reasons: Vec<_> = facts.proofs.iter().filter_map(|(name, proof)| unproven(name, proof)).collect();
    reasons.extend(facts.missing_checks.iter().map(|name| format!("`{name}` is not in a check file")));
    reasons.extend(facts.cause_problem.clone());
    match facts.refactor {
        Some(Refactor::Flaky) => reasons.push("`compare` changes its answer between runs".to_owned()),
        Some(Refactor::Different) => reasons.push("the refactor does not keep the behaviour: `compare` prints something else".to_owned()),
        Some(Refactor::NotCompared | Refactor::Uncovered { .. } | Refactor::Same) | None => {}
    }
    if !facts.check.passed {
        reasons.push("`check` fails on the new code".to_owned());
    }
    if facts.e2e.as_ref().is_some_and(|run| !run.passed) {
        reasons.push("`e2e` fails on the new code".to_owned());
    }
    if facts.check.seconds > facts.check_budget {
        reasons.push(format!("`check` took {} s, over its budget of {} s", facts.check.seconds, facts.check_budget));
    }
    if facts.seconds > facts.gate_budget {
        reasons.push(format!("the gate took {} s, over its budget of {} s", facts.seconds, facts.gate_budget));
    }
    reasons
}

fn unproven(name: &str, proof: &Proof) -> Option<String> {
    let flaky = |runs: &[bool]| runs.contains(&true) && runs.contains(&false);
    if flaky(&proof.old) || flaky(&proof.new) {
        Some(format!("`{name}` changes its answer between runs"))
    } else if !proof.new.contains(&true) {
        Some(format!("`{name}` does not pass on the new code"))
    } else if !proof.old.contains(&false) {
        Some(format!("`{name}` does not fail on the old code, so it proves nothing"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn facts(old: Vec<bool>, new: Vec<bool>, check: bool, e2e: Option<bool>, seconds: u64) -> Facts {
        let run = |passed| Run { passed, seconds: 1 };
        Facts {
            proofs: BTreeMap::from([("adds".to_owned(), Proof { old, new })]),
            missing_checks: vec![],
            check: run(check),
            e2e: e2e.map(run),
            seconds,
            check_budget: 60,
            gate_budget: 300,
            cause_problem: None,
            refactor: None,
            loosened: vec![],
            looks: vec![],
        }
    }

    proptest! {
        #[test]
        fn merges_only_on_a_full_proof(
            old in prop::collection::vec(any::<bool>(), 0..4),
            new in prop::collection::vec(any::<bool>(), 0..4),
            check: bool, e2e: Option<bool>, seconds in 0..600_u64,
        ) {
            let proven = !old.is_empty() && old.iter().all(|pass| !pass) && !new.is_empty() && new.iter().all(|pass| *pass);
            let expected = proven && check && e2e != Some(false) && seconds <= 300;
            prop_assert_eq!(decide(&facts(old, new, check, e2e, seconds)) == Decision::Merge, expected);
        }

        #[test]
        fn an_owner_never_sees_a_change_that_fails(check: bool, loosened: bool) {
            let mut facts = facts(vec![false], vec![true], check, None, 1);
            facts.loosened = loosened.then(|| "factory.toml".to_owned()).into_iter().collect();
            prop_assert_eq!(matches!(decide(&facts), Decision::Owner { .. }), check && loosened);
        }
    }

    #[test]
    fn a_slow_check_is_an_error() {
        let mut facts = facts(vec![false], vec![true], true, None, 100);
        facts.check.seconds = 61;
        insta::assert_compact_debug_snapshot!(decide(&facts), @r#"Refuse { reasons: ["`check` took 61 s, over its budget of 60 s"] }"#);
    }
}
