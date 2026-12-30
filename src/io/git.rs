use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, ensure};

pub struct Repo(PathBuf);

impl Repo {
    pub fn new(path: &Path) -> Self {
        Self(path.to_owned())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn commit(&self, name: &str) -> Result<String> {
        self.git(&["rev-parse", "--verify", "--end-of-options", &format!("{name}^{{commit}}")])
    }

    pub fn merge_base(&self, a: &str, b: &str) -> Result<String> {
        self.git(&["merge-base", a, b])
    }

    pub fn contains(&self, ancestor: &str, commit: &str) -> bool {
        self.git(&["merge-base", "--is-ancestor", ancestor, commit]).is_ok()
    }

    pub fn file(&self, commit: &str, path: &str) -> Result<String> {
        self.git(&["cat-file", "blob", &format!("{commit}:{path}")])
    }

    /// Changed files that match `paths`, keeping only the kinds of change in `filter`.
    pub fn changed(&self, old: &str, new: &str, filter: &str, paths: &[&str]) -> Result<Vec<String>> {
        if paths.is_empty() {
            return Ok(vec![]);
        }
        let filter = format!("--diff-filter={filter}");
        let mut args = vec!["-c", "core.quotePath=false", "diff", "--no-renames", "--name-only", &filter, old, new, "--"];
        args.extend(paths);
        Ok(self.git(&args)?.lines().map(str::to_owned).collect())
    }

    pub fn diff(&self, old: &str, new: &str) -> Result<String> {
        self.git(&["diff", "--no-ext-diff", old, new])
    }

    pub fn mentions(&self, commit: &str, text: &str, paths: &[&str]) -> bool {
        let mut args = vec!["grep", "--quiet", "--fixed-strings", "-e", text, commit, "--"];
        args.extend(paths);
        !paths.is_empty() && self.git(&args).is_ok()
    }

    pub fn loses_lines(&self, old: &str, new: &str, file: &str) -> Result<bool> {
        let stat = self.git(&["diff", "--no-renames", "--numstat", old, new, "--", &format!(":(literal){file}")])?;
        Ok(stat.split('\t').nth(1) != Some("0"))
    }

    pub fn copy_at(&self, commit: &str, dir: &Path) -> Result<Self> {
        let target = dir.to_str().context("the temporary path is not UTF-8")?;
        self.git(&["clone", "--quiet", "--shared", "--no-checkout", ".", target])?;
        let copy = Self::new(dir);
        copy.git(&["checkout", "--quiet", "--detach", commit])?;
        Ok(copy)
    }

    pub fn take_files(&self, commit: &str, files: &[String]) -> Result<()> {
        for file in files {
            self.git(&["checkout", "--quiet", commit, "--", &format!(":(literal){file}")])?;
        }
        Ok(())
    }

    fn git(&self, args: &[&str]) -> Result<String> {
        let out = Command::new("git").arg("-C").arg(&self.0).args(args).output().context("cannot run git")?;
        ensure!(out.status.success(), "git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim());
        Ok(String::from_utf8(out.stdout)?.trim_end().to_owned())
    }
}
