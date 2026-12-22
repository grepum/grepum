# Working on grepum

For people and coding agents that change this repository. To *use* grepum, read
`README.md` or `integrations/claude-code/skills/`.

## Build and check

```
cargo build --release
cargo test --release
./target/release/grepum req check grepum   # its own requirements; CI runs it
```

Use the binary you just built to explore the code: `./target/release/grepum
outline src/spec`, `... callers <fn>`, `... req list`.

## How it fits together

```
git blobs -> facts per file -> graph per tree -> queries -> main.rs prints
             (L1 cache)        (L2 cache)
```

| Path | Role |
|---|---|
| `src/facts.rs` | What one file says, alone. Must depend only on its content: it is cached by blob id. |
| `src/extract.rs`, `src/lang/` | Code files to facts. `lang/mod.rs` explains how to add a language. |
| `src/graph/` | Links facts of all files. `build` splits code (`resolve.rs`) from Markdown (`spec`). |
| `src/spec/` | Requirements and documents. See below. |
| `src/snapshot.rs`, `src/store.rs` | Which files make up a revision or the worktree; the cache in `.git/grepum`. |
| `src/paths.rs` | Paths as git, shells and Windows write them. Compare or print an absolute path only through this. |
| `src/query.rs`, `show.rs`, `refs.rs`, `outline.rs`, `history.rs` | Code queries. |
| `src/main.rs` | Commands, arguments, text and `--json` output. |
| `integrations/claude-code/` | Skills, subagent and hook; compiled into the binary by `src/install.rs`. |

`src/spec/`: `id.rs` (the `req~name~rev` syntax), `markdown.rs` (sections, fields,
EARS check), `json.rs` (rules in JSON, mapped by `grepum.json`), `tags.rs` (`[impl->` comments), `mod.rs` (the `Spec` graph and its
`Trace` links), `query.rs` (search, check, impact, printing), `guide.txt` (what
`grepum req guide` prints).

## Rules to keep

- The rules for requirements and the cache are in `docs/requirements/`, tagged
  in code and tests. Changing what one means: raise its revision, then update
  every place `grepum req check grepum` lists (the `payroll` tags belong to the
  benchmark project in `benchmark/payroll/project`). New behaviour there: add a requirement.
- Requirements never enter `Graph::defs` or `Graph::edges`, so code queries stay
  the same with and without them.
- No Markdown, YAML or requirements package: the format is small on purpose.
  Any new dependency has to pass `deny.toml` and be at least 5 days old.
- A missing link is better than a wrong one. Don't guess; mark or drop.
- Windows is supported. Read a file's content through `extract::normalize`
  (CRLF, byte order mark), take file names from users through `paths::relative`,
  and keep hook commands to syntax that sh and Windows PowerShell 5.1 share.
  Use `cfg!(windows)`, not `#[cfg]`, so every platform compiles the code.
- Output is for agents: `path:line` on every hit so it pipes into `grepum show
  -`, short by default, and an error says what to run next.

## What changes together

| You change | Also update |
|---|---|
| Any type in `facts.rs`, `Graph` or `Spec`, or what extraction yields | `SCHEMA` in `src/store.rs`; old caches would be misread otherwise |
| A command or its output | `README.md`, both `SKILL.md` files, `agents/code-navigator.md` |
| The requirement format | `src/spec/guide.txt`, `README.md`, the `grepum-requirements` skill, tests in `tests/requirements.rs` |
| A file under `integrations/claude-code/` that gets installed | `FILES` in `src/install.rs` |
| Search ranking or what `req` prints | rerun `python3 benchmark/requirements.py` and the numbers in `README.md` |
| Anything users notice | `CHANGELOG.md` |

## Release

Set `version` in `Cargo.toml` and `integrations/claude-code/.claude-plugin/plugin.json`,
build once so `Cargo.lock` follows, add a `CHANGELOG.md` entry, commit, then push
the tag `vX.Y.Z`. The release workflow audits dependencies, builds and publishes.
