# gate

Decides whether a pull request has proof. It runs the checks itself and ignores every claim in the PR. It never merges.

## Use

```sh
cargo run --release -- <repo> <base> <head> <file with the PR description>
```

It prints the evidence record as JSON on stdout. `refuse` exits 1; `merge` and `owner` exit 0. An error in the setup also exits 1, with no evidence.

| Decision | When |
|---|---|
| `refuse` | A named check is not in `check_files`; a new check does not fail 3 times on the old code and pass 3 times on the new code; `check` or `e2e` fails or is too slow; the work record is wrong; the cause names a line or commit that does not exist |
| `owner` | The proof holds, but a look or wording file changed, a check file lost lines, or a rule file changed |
| `merge` | The proof holds and nothing needs a person |

## `factory.toml`

One per project, read from the base commit, so a PR cannot change its own rules. File lists are git pathspecs.

```toml
setup       = "pnpm install --frozen-lockfile"
check       = "pnpm run check"
e2e         = "pnpm run e2e"
one_check   = 'node --test --test-reporter=tap --test-name-pattern="$CHECK" "src/**/*.test.ts" | grep -E "^ *ok [0-9]+ - " | grep -qF -- "- $CHECK"'
check_files = ["src/**/*.test.ts"]
rule_files  = ["biome.json", "package.json", "tsconfig.json"]
look_files  = ["popup.html"]

[budget_seconds]
check = 60
gate  = 300
```

`one_check` must fail when no check has that name. `node --test` and `cargo test` both pass in that case, so read their output. The gate tries a made-up name first and stops with an error if it passes.

## Work record

One `toml` block in the PR description. A `feature` has no `cause`; a `refactor` has no `checks` either.

```toml
issue  = "ACC-41"
source = "user"
kind   = "fix"
checks = ["every row is exported"]

[cause]
first_wrong_state = "src/export.ts:48"
introduced_by     = "4f2c1a9"
why_missed        = "no_check"
prevented_by      = "every row is exported"
```

`source`: `check`, `user`, `scout`, `owner`. `why_missed`: `no_check`, `weak_check`, `check_not_run`, `wrong_check`.

## Limits

- shortcut: a PR can call new behaviour a `refactor` and skip the proof; the breaker (RFC step 5) must cover this before auto-merge.
- shortcut: a new check that fails on the old code only because it cannot compile there counts as a proof; tell the two apart when it first misleads.
- shortcut: the PR's own code runs as the same user as the gate, so it could tamper with the evidence; separate the two before auto-merge.
- Checks must live in their own files. A Rust test inside the file it tests cannot be tried on the old code.

## Checks

Run before every commit:

```sh
cargo clippy --all-targets -- -D warnings && cargo test
```
