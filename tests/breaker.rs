use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

const CONFIG: &str = r#"
check = "true"
one_check = "sh checks/$CHECK.sh"
check_files = ["checks"]
[budget_seconds]
check = 5
gate = 20
[breaker]
file = "checks/breaks.sh"
builds = "sh -n checks/breaks.sh"
"#;

fn git(dir: &Path, args: &[&str]) {
    let ids = ["-c", "user.name=t", "-c", "user.email=t@example.org", "-c", "commit.gpgsign=false"];
    assert!(Command::new("git").arg("-C").arg(dir).args(ids).args(args).status().unwrap().success());
}

/// Attacks a change that adds `add.sh`, with `agent` as a stand-in for the `agy` program.
fn attack(config: &str, agent: &str) -> Output {
    let tmp = tempfile::tempdir().unwrap();
    let (repo, bin) = (tmp.path().join("repo"), tmp.path().join("bin"));
    fs::create_dir_all(repo.join("checks")).unwrap();
    fs::create_dir(&bin).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    fs::write(repo.join("factory.toml"), config).unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "base"]);
    git(&repo, &["checkout", "-qb", "pr"]);
    fs::write(repo.join("add.sh"), "echo $(($1 - $2))\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "change"]);
    let agy = bin.join("agy");
    fs::write(&agy, format!("#!/bin/sh\nmkdir -p checks\n{agent}\n")).unwrap();
    fs::set_permissions(&agy, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    Command::new(env!("CARGO_BIN_EXE_breaker")).arg(&repo).args(["main", "pr"]).env("PATH", path).output().unwrap()
}

fn assert_attack(agent: &str, result: &str, passed: bool) {
    let out = attack(CONFIG, agent);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains(result), "{stdout}{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.success(), passed);
}

#[test]
fn reports_a_test_that_fails_on_the_change() {
    assert_attack(r#"echo 'test "$(sh add.sh 2 3)" = 5' > checks/breaks.sh"#, "\"broken\"", false);
}

#[test]
fn drops_a_test_that_passes_or_does_not_compile() {
    assert_attack("echo 'sh add.sh 2 3' > checks/breaks.sh", "it passes on the change", true);
    assert_attack("echo 'if' > checks/breaks.sh", "it does not compile", true);
}

#[test]
fn tests_the_real_change_not_the_code_the_agent_edited() {
    let agent = r#"echo 'exit 1' > add.sh; echo 'sh add.sh 2 3' > checks/breaks.sh"#;
    assert_attack(agent, "it passes on the change", true);
}

#[test]
fn shows_the_agent_the_change() {
    assert_attack(r#"case "$2" in *'+echo $(($1 - $2))'*) ;; *) echo 'exit 1' > checks/breaks.sh ;; esac"#, "nothing_found", true);
}

#[test]
fn an_agent_that_fails_is_an_error_not_a_pass() {
    let out = attack(CONFIG, "exit 1");
    assert!(!out.status.success() && out.stdout.is_empty());
}

#[test]
fn a_build_that_runs_out_of_time_is_an_error_not_a_pass() {
    let slow = CONFIG.replace("gate = 20", "gate = 1").replace("sh -n checks/breaks.sh", "sleep 60");
    let out = attack(&slow, "echo 'exit 1' > checks/breaks.sh");
    assert!(!out.status.success() && out.stdout.is_empty(), "{}", String::from_utf8_lossy(&out.stdout));
}
