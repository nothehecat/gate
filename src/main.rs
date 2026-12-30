use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use anyhow::{Context, bail};
use gate::core::decide::Decision;
use gate::gate::judge;

fn main() -> anyhow::Result<ExitCode> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [repo, base, head, body_file] = args.as_slice() else {
        bail!("usage: gate <repo> <base> <head> <file with the PR description>");
    };
    let body = std::fs::read_to_string(body_file).with_context(|| format!("cannot read {body_file}"))?;
    let evidence = judge(Path::new(repo), base, head, &body)?;
    writeln!(std::io::stdout(), "{}", serde_json::to_string_pretty(&evidence)?)?;
    Ok(match evidence.decision {
        Decision::Merge | Decision::Owner { .. } => ExitCode::SUCCESS,
        Decision::Refuse { .. } => ExitCode::FAILURE,
    })
}
