use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use anyhow::bail;
use gate::breaker::{Attack, attack};

fn main() -> anyhow::Result<ExitCode> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [repo, base, head] = args.as_slice() else {
        bail!("usage: breaker <repo> <base> <head>");
    };
    let attack = attack(Path::new(repo), base, head)?;
    writeln!(std::io::stdout(), "{}", serde_json::to_string_pretty(&attack)?)?;
    Ok(match attack {
        Attack::Broken { .. } => ExitCode::FAILURE,
        Attack::Unproven { .. } | Attack::NothingFound => ExitCode::SUCCESS,
    })
}
