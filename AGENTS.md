# gate

Decides whether a pull request has proof. It runs the checks itself and ignores every claim in the PR. It never merges.

## Use

```sh
cargo run --release -- <repo> <base> <head> <file with the PR description>
```

It prints the evidence record as JSON on stdout. `refuse` exits 1; `merge` and `owner` exit 0. With a fifth argument, the JSON list of the PR's reviews from GitHub, `owner` exits 1 until the owner's last review approves that exact commit. An error in the setup also exits 1, with no evidence.

| Decision | When |
|---|---|
| `refuse` | A named check is not in `check_files`; a new check does not fail 3 times on the old code and pass 3 times on the new code; `check` or `e2e` fails or is too slow; the work record is wrong; a refactor changes a result; the cause names a line or commit that does not exist |
| `owner` | The proof holds, but nothing compares the old and new results of a refactor, a look or wording file changed, a check file lost lines, or a rule file (including any top-level file, `**/AGENTS.md`, `factory.toml`, or `.github`) changed |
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

## Refactors

A refactor has no new check. It can prove itself if `factory.toml` has this:

```toml
[compare]
run    = "cargo run --quiet --example every_result"
covers = ["src/parser"]
```

`run` puts fixed inputs through the code and prints every result. The gate runs it 3 times on the old code and 3 times on the new code.

| Output | Decision |
|---|---|
| The same bytes every time | `merge` |
| Different, or the new code fails | `refuse` |
| Changes between runs of the same code | `refuse` |
| Empty or failed on the old code, no `[compare]`, or a changed file outside `covers` | `owner` |

## The breaker

A second program. It gives the change to an agent from another vendor (Gemini, through Antigravity's `agy`), which may only write one test. The agent's opinion counts for nothing: the breaker runs that test on a clean copy of the change.

```sh
breaker <repo> <base> <head>
```

| Result | Exit | Means |
|---|---|---|
| `broken` | 1 | The test compiles and fails 3 times. Fix the bug and keep the test under a real name, or show the owner why the test is wrong |
| `unproven` | 0 | The test does not compile, or passes at least once |
| `nothing_found` | 0 | The agent wrote no test |

If the agent fails or runs out of quota, it exits 1 with no result, never a pass. It needs this in `factory.toml`:

```toml
[breaker]
file   = "tests/breaker.rs"
builds = "cargo test --locked --no-run"
```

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

- shortcut: `compare` only sees the inputs it tries; add inputs when a refactor breaks something it did not see.
- shortcut: a new check that fails on the old code only because it cannot compile there counts as a proof; tell the two apart when it first misleads.
- shortcut: the PR's own code runs as the same user as the gate, so it could tamper with the evidence; separate the two before auto-merge.
- shortcut: the breaker runs on Jack's Mac, before a PR, because `agy` uses Jack's login; GitHub does not know whether it ran. Close this before auto-merge.
- shortcut: `agy` can read other files on the Mac, and the change it reads could contain instructions; run it as its own macOS user before a stranger's PR goes through it.
- Remove the breaker if it finds nothing in 30 PRs.
- Checks must live in their own files. A Rust test inside the file it tests cannot be tried on the old code.

## Checks

Run before every commit:

```sh
cargo clippy --all-targets -- -D warnings && cargo test
```
