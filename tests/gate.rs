use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

const CONFIG: &str = r#"
check = "for t in checks/*.sh; do sh $t || exit 1; done"
one_check = "sh checks/$CHECK.sh"
check_files = ["checks"]
rule_files = ["config/lint.toml"]
look_files = ["ui/popup.html"]
[budget_seconds]
check = 5
gate = 20
"#;
const ADDS: (&str, &str) = ("checks/adds.sh", "# adds\ntest \"$(sh src/add.sh 2 3)\" = 5\n");
const FIXED: (&str, &str) = ("src/add.sh", "echo $(($1 + $2))\n");

struct Project(TempDir);

impl Project {
    fn new(config: &str) -> Self {
        let project = Self(tempfile::tempdir().unwrap());
        project.git(&["init", "-q", "-b", "main"]);
        project.commit(&[
            ("factory.toml", config),
            ("AGENTS.md", "# test\n"),
            ("src/add.sh", "echo $(($1 - $2))\n"),
            ("ui/popup.html", "<p>Add</p>\n"),
            ("checks/runs.sh", "sh src/add.sh 1 1\n"),
        ]);
        project.git(&["checkout", "-q", "-b", "pr"]);
        project
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn git(&self, args: &[&str]) {
        let ids = ["-c", "user.name=t", "-c", "user.email=t@example.org", "-c", "commit.gpgsign=false"];
        assert!(Command::new("git").arg("-C").arg(self.path()).args(ids).args(args).status().unwrap().success());
    }

    fn commit(&self, files: &[(&str, &str)]) -> &Self {
        for (name, text) in files {
            let file = self.path().join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", "change"]);
        self
    }

    fn output(&self, record: &str) -> Output {
        self.command(record).output().unwrap()
    }

    fn command(&self, record: &str) -> Command {
        let body = self.path().join(".git/body.md");
        fs::write(&body, format!("Text\n```toml\nissue = \"ACC-1\"\nsource = \"user\"\n{record}\n```\n")).unwrap();
        let mut gate = Command::new(env!("CARGO_BIN_EXE_gate"));
        gate.arg(self.path()).args(["main", "pr"]).arg(&body);
        gate
    }

    fn judge(&self, record: &str) -> (bool, Value) {
        let out = self.output(record);
        let evidence = serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&out.stderr)));
        (out.status.success(), evidence)
    }
}

fn fix(check: &str) -> String {
    format!(
        "kind = \"fix\"\nchecks = [\"{check}\"]\n[cause]\nfirst_wrong_state = \"src/add.sh:1\"\nintroduced_by = \"main\"\nwhy_missed = \"no_check\"\nprevented_by = \"{check}\""
    )
}

fn assert_judged(project: &Project, record: &str, decision: &str, reason: &str) {
    let (passed, evidence) = project.judge(record);
    assert_eq!(evidence["decision"], decision, "{evidence:#}");
    assert_eq!(passed, decision != "refuse");
    assert!(evidence["reasons"].to_string().contains(reason), "{evidence:#}");
}

#[test]
fn merges_a_proven_fix() {
    let project = Project::new(CONFIG);
    assert_judged(project.commit(&[ADDS, FIXED]), &fix("adds"), "merge", "");
}

#[test]
fn refuses_a_check_that_already_passes_on_the_old_code() {
    let project = Project::new(CONFIG);
    project.commit(&[("checks/weak.sh", "# weak\nsh src/add.sh 2 3\n"), FIXED]);
    assert_judged(&project, &fix("weak"), "refuse", "does not fail on the old code");
}

#[test]
fn refuses_a_fix_that_does_not_work() {
    let project = Project::new(CONFIG);
    assert_judged(project.commit(&[ADDS]), &fix("adds"), "refuse", "does not pass on the new code");
}

#[test]
fn refuses_a_check_that_changes_its_answer() {
    let project = Project::new(CONFIG);
    let flaky = "# flaky\ntest \"$(sh src/add.sh 2 3)\" = 5 || exit 1\ntest ! -e ran || { rm ran; exit 1; }\ntouch ran\n";
    project.commit(&[("checks/flaky.sh", flaky), FIXED]);
    assert_judged(&project, &fix("flaky"), "refuse", "changes its answer");
}

#[test]
fn refuses_a_check_outside_the_check_files() {
    let project = Project::new(&CONFIG.replace("sh checks/$CHECK.sh", "sh src/$CHECK.sh"));
    project.commit(&[("src/adds.sh", ADDS.1), FIXED]);
    assert_judged(&project, &fix("adds"), "refuse", "not in a check file");
}

#[test]
fn stops_when_one_check_passes_without_a_check() {
    let project = Project::new(&CONFIG.replace("sh checks/$CHECK.sh", "test ! -e checks/$CHECK.sh || sh checks/$CHECK.sh"));
    let out = project.commit(&[ADDS, FIXED]).output(&fix("adds"));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && stderr.contains("passes for a check that does not exist"), "{stderr}");
}

#[test]
fn refuses_a_made_up_cause() {
    let project = Project::new(CONFIG);
    project.commit(&[ADDS, FIXED]);
    assert_judged(&project, &fix("adds").replace("src/add.sh:1", "src/add.sh:99"), "refuse", "first_wrong_state");
    assert_judged(&project, &fix("adds").replace("src/add.sh:1", "checks:1"), "refuse", "first_wrong_state");
    assert_judged(&project, &fix("adds").replace("\"main\"", "\"pr\""), "refuse", "introduced_by");
}

#[test]
fn refuses_a_refactor_that_breaks_an_old_check() {
    let project = Project::new(CONFIG);
    assert_judged(project.commit(&[("src/add.sh", "exit 1\n")]), "kind = \"refactor\"", "refuse", "`check` fails");
}

#[test]
fn builds_each_copy_in_its_own_folder() {
    let project = Project::new(CONFIG);
    project.commit(&[("checks/own.sh", "mkdir -p target && test \"$CARGO_TARGET_DIR\" -ef target && test \"$CARGO_BUILD_BUILD_DIR\" -ef target\n")]);
    assert_judged(&project, "kind = \"refactor\"", "owner", "nothing proves");
}

#[test]
fn stops_a_check_that_hangs() {
    let project = Project::new(&CONFIG.replace("gate = 20", "gate = 1"));
    assert_judged(project.commit(&[("src/add.sh", "sleep 60\n")]), "kind = \"refactor\"", "refuse", "`check` fails");
}

#[test]
fn asks_the_owner_about_a_new_look_a_lost_check_and_a_changed_rule() {
    for (file, text, reason) in [
        ("ui/popup.html", "<p>Sum</p>\n", "looks or reads"),
        ("checks/runs.sh", "true\n", "may loosen a rule"),
        (".github/workflows/ci.yml", "on: push\n", "may loosen a rule"),
        ("config/lint.toml", "strict = false\n", "may loosen a rule"),
    ] {
        let project = Project::new(CONFIG);
        assert_judged(project.commit(&[(file, text)]), "kind = \"refactor\"", "owner", reason);
    }
}

#[test]
fn asks_the_owner_about_any_root_file_or_agents_md() {
    for (file, text) in [
        ("AGENTS.md", "# changed\n"),
        ("sub/AGENTS.md", "# nested\n"),
        ("root.txt", "new root file\n"),
    ] {
        let project = Project::new(CONFIG);
        assert_judged(project.commit(&[ADDS, FIXED, (file, text)]), &fix("adds"), "owner", "may loosen a rule");
    }
}

#[test]
fn uses_the_rules_on_main_not_the_ones_in_the_pr() {
    let project = Project::new(CONFIG);
    let easy = CONFIG.replace("one_check = \"sh checks/$CHECK.sh\"", "one_check = \"false\"");
    project.commit(&[ADDS, ("factory.toml", &easy)]);
    assert_judged(&project, &fix("adds"), "refuse", "does not pass on the new code");
}

#[test]
fn waits_until_the_owner_approves_this_exact_change() {
    let project = Project::new(CONFIG);
    project.commit(&[("ui/popup.html", "<p>Sum</p>\n")]);
    let head = Command::new("git").arg("-C").arg(project.path()).args(["rev-parse", "pr"]).output().unwrap();
    let head = String::from_utf8(head.stdout).unwrap();
    let review = |who: &str, state: &str, commit: &str| {
        serde_json::json!({ "author_association": who, "state": state, "commit_id": commit.trim(), "user": { "login": "x" } })
    };
    let approved = review("OWNER", "APPROVED", &head);
    for (reviews, passes) in [
        (vec![], false),
        (vec![approved.clone()], true),
        (vec![approved.clone(), review("OWNER", "COMMENTED", &head)], true),
        (vec![approved.clone(), review("OWNER", "CHANGES_REQUESTED", &head)], false),
        (vec![review("OWNER", "DISMISSED", &head)], false),
        (vec![review("OWNER", "APPROVED", "an older commit")], false),
        (vec![review("NONE", "APPROVED", &head)], false),
    ] {
        let file = project.path().join(".git/reviews.json");
        fs::write(&file, serde_json::to_string(&reviews).unwrap()).unwrap();
        let out = project.command("kind = \"refactor\"").arg(&file).output().unwrap();
        assert_eq!(out.status.success(), passes, "{reviews:?}: {}", String::from_utf8_lossy(&out.stderr));
    }
}

#[test]
fn an_approval_cannot_save_a_change_that_fails() {
    let project = Project::new(CONFIG);
    project.commit(&[("src/add.sh", "exit 1\n")]);
    let file = project.path().join(".git/reviews.json");
    let head = Command::new("git").arg("-C").arg(project.path()).args(["rev-parse", "pr"]).output().unwrap();
    let commit = String::from_utf8(head.stdout).unwrap();
    let review = serde_json::json!([{ "author_association": "OWNER", "state": "APPROVED", "commit_id": commit.trim() }]);
    fs::write(&file, review.to_string()).unwrap();
    assert!(!project.command("kind = \"refactor\"").arg(&file).output().unwrap().status.success());
}

#[test]
fn refuses_an_argument_it_does_not_know() {
    let project = Project::new(CONFIG);
    let reviews = project.path().join(".git/reviews.json");
    fs::write(&reviews, "[]").unwrap();
    let out = project.command("kind = \"refactor\"").arg(&reviews).arg("extra").output().unwrap();
    assert!(!out.status.success() && out.stdout.is_empty());
}

#[test]
fn asks_the_owner_about_new_behaviour_that_is_called_a_refactor() {
    let project = Project::new(CONFIG);
    assert_judged(project.commit(&[FIXED]), "kind = \"refactor\"", "owner", "nothing proves that it keeps the behaviour");
}

const REFACTOR: &str = "kind = \"refactor\"";

fn comparing(run: &str) -> Project {
    Project::new(&format!("{CONFIG}[compare]\nrun = \"{run}\"\ncovers = [\"src/add.sh\"]\n"))
}

#[test]
fn merges_a_refactor_that_gives_the_same_results() {
    let project = comparing("sh src/add.sh 2 3; sh src/add.sh 0 0");
    assert_judged(project.commit(&[("src/add.sh", "expr $1 - $2 || true\n")]), REFACTOR, "merge", "");
}

#[test]
fn refuses_a_refactor_that_changes_a_result() {
    let project = comparing("sh src/add.sh 0 0; sh src/add.sh 2 3");
    assert_judged(project.commit(&[FIXED]), REFACTOR, "refuse", "does not keep the behaviour");
    let wider = comparing("sh src/add.sh 2 3");
    assert_judged(wider.commit(&[FIXED, ("src/other.sh", "echo 1\n")]), REFACTOR, "refuse", "does not keep the behaviour");
    let crashes = comparing("sh src/add.sh 2 3");
    assert_judged(crashes.commit(&[("src/add.sh", "echo $(($1 - $2)); [ $1 = 1 ]\n")]), REFACTOR, "refuse", "does not keep the behaviour");
}

#[test]
fn refuses_a_comparison_that_changes_its_answer() {
    let project = comparing("sh src/add.sh 2 3; date +%N; echo $$");
    assert_judged(project.commit(&[("src/add.sh", "expr $1 - $2 || true\n")]), REFACTOR, "refuse", "changes its answer");
}

#[test]
fn asks_the_owner_when_the_comparison_cannot_see_the_whole_refactor() {
    let project = comparing("sh src/add.sh 2 3");
    project.commit(&[("src/add.sh", "expr $1 - $2 || true\n"), ("src/other.sh", "echo 1\n")]);
    assert_judged(&project, REFACTOR, "owner", "src/other.sh");
    for useless in ["true", "sh src/add.sh 2 3; false"] {
        let project = comparing(useless);
        assert_judged(project.commit(&[("src/add.sh", "expr $1 - $2 || true\n")]), REFACTOR, "owner", "nothing proves");
    }
}
