use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use anyhow::{Context, bail};
use gate::core::decide::Decision;
use gate::core::review::{Review, owner_approved};
use gate::gate::judge;

fn main() -> anyhow::Result<ExitCode> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let ([repo, base, head, body_file], reviews_file) = (match args.as_slice() {
        [required @ .., reviews] if required.len() == 4 => (required, Some(reviews)),
        required => (required, None),
    }) else {
        bail!("usage: gate <repo> <base> <head> <file with the PR description> [<file with the PR's reviews>]");
    };
    let reviews: Option<Vec<Review>> = reviews_file
        .map(|file| {
            let text = std::fs::read_to_string(file).with_context(|| format!("cannot read {file}"))?;
            serde_json::from_str(&text).with_context(|| format!("{file} is not a list of reviews"))
        })
        .transpose()?;
    let body = std::fs::read_to_string(body_file).with_context(|| format!("cannot read {body_file}"))?;
    let evidence = judge(Path::new(repo), base, head, &body)?;
    writeln!(std::io::stdout(), "{}", serde_json::to_string_pretty(&evidence)?)?;
    Ok(match evidence.decision {
        Decision::Owner { .. } if reviews.is_some_and(|reviews| !owner_approved(&reviews, &evidence.new)) => {
            writeln!(std::io::stderr(), "::error::The proof holds, but the owner must approve this commit first.")?;
            ExitCode::FAILURE
        }
        Decision::Merge | Decision::Owner { .. } => ExitCode::SUCCESS,
        Decision::Refuse { .. } => ExitCode::FAILURE,
    })
}
