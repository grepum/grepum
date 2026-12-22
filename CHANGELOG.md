# Changelog

## 0.7.0

- **Requirements kept as JSON** (#4): `grepum.json` maps files and fields to an
  id, revision, EARS sentence, source and the other fields, so rules a program
  reads at runtime need no copy in Markdown. They work in every command like
  those in Markdown, and the two can depend on each other.
- **Reviews** (#4): `Reviewed: ~2, 2026-12-01, Jane Doe` records who confirmed
  which revision. A review of an older revision is a warning; `req check
  --reviewed` makes a missing or stale one an error, and `req list` and `req
  find` take `--unreviewed`.
- **`req impact` lists what uses a rule's code** (#4), such as the object that
  collects rules and the functions that run it, with the other rules used there.
  Marked as inferred (`used-by`).
- **Parameterized tests** (#4): a tag on a test that runs once per case is shown
  as `(parameterized)`. A tag above one row of the cases links that row.
- **`refs` finds functions used as values**: in lists, objects, arguments and
  assignments, in every language. In TypeScript and JavaScript, calls through an
  object of functions (`rules.overtime()` with `rules = release2026`) link too,
  so `callers overtime` finds them.
- `req check` reports misspelled fields (`Depnds:`), which were read as text.
- **`grepum install claude` could replace your settings**: a `settings.json`
  that isn't UTF-8 (such as one written by PowerShell's `>`) was treated as
  missing and overwritten without a backup. It now stops and changes nothing;
  UTF-8 with a byte order mark is read normally. Affected every platform.
- **Windows**:
  - The session hook no longer needs Git Bash: it runs in PowerShell. The
    project-scope and plugin hooks work in sh, Git Bash and PowerShell. Run
    `grepum install claude` again to get them.
  - Claude Code's files go to the user profile even if `HOME` points elsewhere.
  - `grepum upgrade` works when started from PowerShell 7, no longer passes
    `\\?\` paths to the installer, and puts the old binary back if it fails.
  - Files with CRLF line endings give the same facts as their blobs.
  - A cache file briefly held open by another process no longer fails a query.
  - `git` from MSYS2 or Cygwin works; `grepum html --open` works.
- **Files with a byte order mark**: a requirement or section on the first line
  of a Markdown file was missed, and `tsconfig.json` was ignored.
- `show`, `outline` and `refs` accept `src\a.py:12`, `src\a.py:save` and
  absolute paths in folders with spaces, for documents too. Piped text no longer
  ends at the first character that isn't UTF-8.
- `.CPP`, `.MD` and other upper-case extensions are recognised.

## 0.6.0

- **Requirements** (`grepum req`): write the rules a system must follow as
  Markdown sections with an id (`req~payroll.overtime.premium~2`) and one EARS
  sentence, and tag code and tests with `[impl->...]` / `[test->...]` comments.
  - `req list` shows areas or their rules, `req find` searches (`--on <date>`,
    `--not <word>`), `req impact` follows dependencies to code and tests,
    `req check` reports uncovered, stale, overlapping and broken ones (exit 1),
    `req guide` prints the format.
  - `show`, `refs`, `log`, `diff`, `outline`, `context`, `summary`, `export`,
    `--rev` and `--json` know requirements. The code graph and all code queries
    are unchanged: identical on flask, hono, ripgrep, fzf and leveldb.
  - No new dependencies: ids, fields and tags are read by a small parser.
- **`grepum doc find`**: search the repository's other Markdown by section.
- **Claude Code**: a second skill, `grepum-requirements`. Run `grepum install
  claude` again to get it.
- **The cache no longer grows without limit**: the 50 most recently used graphs
  are kept, and caches of other grepum versions are removed after 14 idle days.
- `grepum clear` also deletes the private caches of all other worktrees.
- `AGENTS.md`: how the code is organised and what has to change together.
- **Benchmarks** (`benchmark/requirements.py`): `grepum req` against grep on up
  to 2,100 rules, and an agent task with and without it.

## 0.5.2

- **Dependency security & audit updates**:
  - Updated `serde_json` from `1.0.154` to `1.0.157` (addresses
    RUSTSEC-2026-0649, RUSTSEC-2026-0650, and RUSTSEC-2026-0659).
  - Updated `serde`, `serde_core`, and `serde_derive` from yanked `1.0.229` to
    `1.0.230`.

## 0.5.1

- **No panic on broken pipes** (#1): piping large output into `head` or
  another consumer that closes early (`grepum outline big.ts | head -2`,
  `--json`, `export`) exits cleanly with status 0 instead of panicking with
  `Broken pipe`. Works on Unix and Windows; output is also buffered.
- **No false `(inferred)` call edges on values from external imports** (#2):
  a binding initialised from an external import (`const schema = z.object(...)`,
  chained calls, member accesses, aliases, class fields, and re-exports) is
  tracked as external, so calling a method on it no longer links to a
  same-named local method.
- **Rust crate roots without `src/`**: `crate::` imports now resolve in
  crates whose `main.rs`/`lib.rs` sits outside a `src/` directory (e.g.
  `crates/core/main.rs`), instead of being treated as external.
- **Benchmark against plain grep** (`benchmark/vs_grep.py`): tokens an agent
  reads to answer "who calls X", "read X" and "what's in this file" with
  grepum versus `git grep` and reading files, and who-calls recall/precision
  against the synthetic projects' call graphs and the TypeScript compiler on
  hono. Charts in the README.

## 0.5.0

- **`grepum refs <Symbol>`**: every place that uses a symbol, beside calls:
  constructions, subclasses, type uses (signatures, annotations, generic
  arguments, struct literals and patterns) and member accesses (reads,
  writes, a method passed as a value). One line per site with its code, so
  `grepum refs X | grepum show -` prints the functions that use it.
  `-k field,type,...` filters by kind. Members link only through a known
  receiver type (`self`, typed parameters and fields, C++ implicit `this->`);
  generic parameters, unknown receivers and same-named types in other files
  aren't linked.
- **Fields are definitions** (`DefKind::Field`): struct and class fields,
  `self.x`/`this.x` assignments, class attributes, TS constructor parameter
  properties and interface properties, with Unreal `UPROPERTY` specifiers.
  `outline` lists them; `show Type.field` prints one. `find` leaves them out,
  and a bare name prefers a function over a field.
- Call and inherit edges, and their statistics, are unchanged on every
  benchmark repo (flask, hono, ripgrep, fzf, leveldb, grepum). Indexing from
  scratch takes 5-30% longer and the cache grows 40-100%; queries take as
  long as before. `index` reports how many type uses and member accesses
  linked.
- `outline` signatures stop before comments that precede the body
  (`def push(self) -> None:  # ...`).
- **`grepum outline <file|dir|Type>`**: a table of contents. One line per
  definition with its line range, its signature (the source up to its body,
  on one line) and how many places call it; no bodies. A type lists its
  members wherever they're written (Rust `impl` blocks in other files, C++
  out-of-line methods, Go receivers). Methods in an `impl`/`namespace` block
  sit under that block's header; function-local definitions are left out.
  `-d 1` shows the top level only, `-` reads files from stdin (`rg -n`/`rg -l`
  output), `--json` for tools. On hono, `outline src` is 14x smaller than the
  source it describes.

## 0.4.0

- **`grepum show <symbol>`** prints a definition's source, exactly as far as
  its syntax reaches (braces, indentation), with what belongs to it: doc
  comments, attributes, decorators, `template<...>`, Unreal `UFUNCTION(...)`.
  A C++ prototype shows its out-of-line body. `show -` reads targets from
  stdin: any `path:line` (grepum's own output, `rg -n`, compiler errors)
  names the function around that line, so `grepum callers X | grepum show -`
  prints every caller. `--callees` adds what it calls, `--rev` reads a commit,
  `--json` for tools. Definitions over `--max-lines` (200) keep their
  signature, start and end.
- **Each language is a module behind one interface** (`src/lang/`): its
  syntax handling, its module resolution (imports, includes, packages) and
  its resolution rules as data. The extractor and resolver no longer branch
  on the language. Output is unchanged on the benchmark repos, except:
- **Go has its own list of standard-library method names**, so calls like
  `cmd.Wait()` or `ticker.Stop()` on an unknown receiver are no longer
  guessed to be a project method (11 wrong links fewer on fzf).
- Output order is deterministic (inherit edges and imports were in hash order).

## 0.3.0

TypeScript, scored against the TypeScript compiler on two real repos
(`benchmark/ts/run.sh`): hono 88.9% -> 91.9% of calls found and 95.9% ->
98.7% of links right; excalidraw 79.4% -> 97.1% found, 95.9% -> 98.2% right.

- **tsconfig `paths` and `baseUrl`**, including ones inherited through
  `extends`, and **workspace packages** (`import { x } from '@acme/geo'`)
  resolve to the source files. Edits to tsconfig/package.json in a dirty
  worktree take effect immediately.
- **JSX components are calls**: `<Widget />` and `<Toolbar.Item />` link to
  the component, including ones wrapped in `memo`/`forwardRef`.
- **Exports without `from`**: `export default Scene;`, `export { a as b }`
  and `export { importedName }` are followed.
- **Getters and interface properties type members**: `get req(): HonoRequest`
  makes `c.req.header()` resolve.
- **Object-literal namespaces**: `const util = { fmt() {}, parse: (s) => s }`
  makes `util.fmt()` link to `util.fmt` (shown as kind `object`).
- **Generic constraints**: `<T extends Repo>(r: T) => r.find()`.
- **Fewer wrong links**: `console.*` and other JS globals are never project
  methods; parameters and locals (also destructured ones) shadow same-named
  functions elsewhere, from the line they're bound on, in every language;
  functions nested in another function are only reachable from inside it; an
  interface or type alias is never a call target.
- **5-day dependency cooldown.** `cargo update` (Cargo 1.100+) skips crate
  versions younger than 5 days, and the release audit fails if `Cargo.lock`
  holds one. clap and regex were pinned back to their previous releases
  (4.6.7, 1.13.1); 0.2.1 had shipped versions 2-3 days old.

## 0.2.1

- **C++: calls through members used without `this->` now resolve** (the
  Unreal default), including `TUniquePtr`/`TSharedPtr` chains such as
  `State->Rides->show(...)` and members inherited from base classes. On a
  1,100-file Unreal project this added 764 call edges; the 39 edges it
  removed were all wrong targets now replaced by the right class.
- **C++ type aliases are followed** (`using Core = parts::JobCore;`, typedefs),
  so receivers typed through an alias reach the real class.
- **`callers` is honest about misses**: "(no callers found)" plus a reminder to
  confirm with a text search before treating code as dead.
- **Unknown symbols suggest the closest names** instead of only pointing at
  `find`.
- **`find` keeps results broad**: at most three members of one class before
  other matches, so a neighbouring class isn't pushed off the list.
- The Claude Code skill and agent now spell out what a call graph can't see
  (iteration by type, shared data, config and asset files).

## 0.2.0

- **`grepum html`**: a self-contained, offline HTML viewer for the graph. A
  folder map with call traffic, and a focus view with a symbol's callers and
  callees two steps each way, plus search and shareable `#focus=` links.
- **Dependency audit before every release**: `cargo deny check` (RustSec
  advisories, licenses, bans, sources) gates the release workflow, and also
  runs on dependency changes and weekly.
- **Git hooks are safe around other people's hooks**: hooks in other
  languages are skipped instead of broken; a hooks directory that is part of
  the working tree (`core.hooksPath` to committed team hooks) is refused unless
  `--force`; existing hooks keep their permissions and are restored exactly on
  uninstall; the background refresh no longer inherits `GIT_INDEX_FILE` and
  friends from the hook.
- **Windows**: the Claude Code session hook works under Git Bash (no more
  `\\?\` paths), project-scope installs write a portable PATH-based hook
  without machine paths, and `grepum status` uses consistent separators.

## 0.1.0

First public release: content-addressed code graph in `.git`, shared across
worktrees; Python, TypeScript/JavaScript, Rust, Go and C/C++ (Unreal Engine 5);
`grepum log` and `find --history`; Claude Code skill, agent and session hook;
prebuilt binaries with `install.sh` and `grepum upgrade`.
