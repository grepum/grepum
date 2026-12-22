# grepum

<img src="docs/explainer/title.png" alt="grepum: grep 'em: every definition, caller and callee, in every worktree." width="840">

A code graph woven into git. Definitions, calls, imports and inheritance for
Python, TypeScript/JavaScript, Rust, Go and C/C++ (with Unreal Engine 5
awareness), cached by **git object id** inside
your repository's own `.git` directory, so every worktree, branch and commit
shares the work.

It also links **requirements** to that code: write the rules your system must
follow in Markdown, and agents can search them, see which code and tests carry
them out, and find what a rule change affects. See [Requirements](#requirements).

## Install

```
curl -fsSL https://raw.githubusercontent.com/grepum/grepum/main/install.sh | sh
```

On Windows, in PowerShell:

```
irm https://github.com/grepum/grepum/releases/latest/download/grepum-installer.ps1 | iex
grepum install claude      # in a new terminal; sets up Claude Code
```

Both download a prebuilt binary into `~/.local/bin` (x86_64 and arm64).
`install.sh` also asks whether to set up Claude Code; its flags go after
`sh -s --`:

```
... | sh -s -- --claude user      # + Claude Code skill, code-navigator agent and session hook for all projects
... | sh -s -- --claude project   # ...or only for the repo you run it in (commit .claude/ to share)
... | sh -s -- --git-hooks        # + keep the graph warm after commits/checkouts in the current repo
... | sh -s -- --uninstall        # remove all of the above
```

Other ways to get the binary:

```
grepum upgrade                                    # update an installed grepum to the latest release
./install.sh --from-source                        # from a checkout (needs Rust)
```

The integrations can also be managed directly: `grepum install claude
[--scope user|project] [--dry-run]`, `grepum uninstall claude`,
`grepum install git-hooks`.

Windows needs [Git for Windows](https://git-scm.com/download/win); grepum works
the same in PowerShell, cmd and Git Bash. The binary is x86_64 and runs on arm64
through Windows' emulation. `install.sh` also works in Git Bash.

## Usage

```
grepum index                     # graph of this worktree (incl. uncommitted edits)
grepum find order service        # ranked symbol search
grepum callers OrderService.get  # who calls it (--depth N for transitive)
grepum callees run_order
grepum refs Order.total          # every use: calls, type uses, field reads/writes, callbacks, subclasses
grepum outline src/orders.py     # what a file/dir/type contains: signatures + line ranges, no bodies
grepum show OrderService.get     # its source: exactly the function, with doc comment/decorators
grepum callers OrderService.get | grepum show -   # ...of every caller (any `path:line` input works)
grepum context "checkout payment"   # compact neighbourhood, sized for an agent prompt
grepum diff main                 # symbols + call edges added/removed vs main
grepum --rev v1.2 callers save   # query any commit, no checkout needed
grepum log Flask.wsgi_app         # commits that added/modified/moved/removed it, across files
grepum find json encoder --history   # also finds deleted symbols + the commit to `git show`
grepum summary                   # short orientation for an agent's context
grepum html --open               # explore the graph in your browser (one offline HTML file)
grepum html Flask.wsgi_app       # ...starting at one symbol's callers and callees
grepum hooks install             # keep the graph warm after commit/checkout/merge/rebase

grepum req list                  # requirements: areas, or the rules of an area
grepum req find overtime premium # search rules; each hit has its full sentence and coverage
grepum req impact <id>           # rules, code and tests a rule change affects, and what uses that code
grepum req check                 # uncovered, stale and broken links (exit 1: use it in CI)
grepum doc find rollout plan     # search the other Markdown: plans, decisions, guides
```

Any command takes `--json`.

Which command for which question:

| Question | Command | Searches |
|---|---|---|
| Where or how is it done? | `grepum find` | code only |
| What must the system do? | `grepum req find` | requirements only |
| Why, or what is planned? | `grepum doc find` | other Markdown only |

After that, `show`, `refs`, `log`, `diff`, `--rev` and `--json` work on all of
them: `grepum show` takes a symbol, a requirement id or any `path:line`.

## Requirements

A requirement is a heading, an id, and one sentence, in any Markdown file
(rules your program already keeps [as JSON](#rules-kept-as-json) work too):

```markdown
## Overtime premium
`req~payroll.overtime.premium~2`

WHEN an employee's weekly hours exceed the contractual threshold,
the payroll engine SHALL pay the premium rate on the excess hours.

- Valid: 2026-01-01..
- Source: Collective agreement 2026, section 7
- Depends: req~payroll.time.weekly-hours~1
- Cases: cases/overtime-2026.csv
- Reviewed: ~2, 2026-12-01, Jane Doe
```

The sentence follows [EARS](https://en.wikipedia.org/wiki/Easy_Approach_to_Requirements_Syntax),
a convention for writing requirements in plain English with `WHILE`, `WHEN`,
`IF ... THEN` and `SHALL`. The id is `req~<name>~<revision>`. All fields are
optional. Code and tests point back with a tag in a comment above them:

```ts
// [impl->req~payroll.overtime.premium~2]
export function overtimePremium(hours: Decimal, contract: Contract) { ... }

// [test->req~payroll.overtime.premium~2]
it('pays the premium above the threshold', () => { ... })
```

That's the whole language; `grepum req guide` prints it with every field. There
is nothing to configure for Markdown: it is the source of truth, and the links are
part of the same cached graph as the code, for every worktree and commit.

- **From rule to code and back.** `grepum show 'req~payroll.overtime.premium~2'`
  prints the rule with its code, tests, dependent rules and documents that
  mention it. `grepum show overtimePremium` names the rules it implements.
- **Rules change.** When a rule's meaning changes, raise its revision. `grepum
  req check` then lists every tag and dependency still written for the old
  one. `grepum req impact` shows what builds on a rule before you touch it.
- **Rules meet in code.** `req impact` also lists what uses the tagged code
  (`used-by`), such as the object that collects the rules of a release and the
  function that runs it, with the other rules used there. That comes from the
  code graph, not from a tag, so it's a hint where to look.
- **Tested isn't confirmed.** `Reviewed:` records who confirmed a rule, when and
  for which revision; raising the revision makes it stale. `req list
  --unreviewed` lists what's open and `req check --reviewed` makes it an error.
- **Many cases, one test.** A tag on a test in a loop, on `test.each` or on
  `pytest.mark.parametrize` is shown as `(parameterized)`: it doesn't say which
  case covers the rule. Put the tag above the row in the list of cases instead:

  ```ts
  const cases = [
    // [test->req~payroll.overtime.premium~2]
    { name: '45 hours', hours: 45, expected: 25 },
  ```
- **Rules have dates.** Two revisions can be in force side by side, each with
  its own `Valid:` range and its own code; `--on 2025-06-30` searches the rules
  of that day. `req check` reports ranges that overlap.
- **CI.** `grepum req check` exits with 1 when a rule has no code or test, a
  tag is stale, or a reference is broken. `Status: draft` exempts a rule that
  isn't built yet; `Needs: none` one that needs no code, such as a definition.

### Rules kept as JSON

If the program itself reads the rules, they don't need a second copy in
Markdown. `grepum.json` at the top of the repository says where they are and how
their fields make a requirement:

```json
{ "requirements": [{
    "files": "src/rules/**/*.json",
    "id": "payroll.{key}",
    "revision": "version",
    "title": "title",
    "sentence": ["WHEN {condition}, the payroll engine SHALL {action}.",
                 "The payroll engine SHALL {action}."],
    "source": "{sources.law} section {sources.section}",
    "valid": "{validFrom}..{validTo}",
    "reviewed": "~{review.version}, {review.date}, {review.by}"
}] }
```

```json
{ "key": "night", "version": 2, "title": "Night work",
  "condition": "a shift is between 23:00 and 06:00", "action": "pay the night supplement",
  "sources": [{ "law": "ArbZG", "section": 6 }], "validFrom": "2026-01-01" }
```

This rule is `req~payroll.night~2`: "WHEN a shift is between 23:00 and 06:00, the
payroll engine SHALL pay the night supplement." It takes the same EARS check, tags,
dates, reviews and commands as one in Markdown, and the two can depend on each other.

A value is the name of a field (`a.b` for a nested one) or text with `{field}` in
it. The first `sentence` whose fields a rule has is used. `depends`, `needs`,
`cases` and `status` can be mapped too. A file holds one rule or a list; `"rules":
"data.rules"` names the field with the list, or with an object of rules, whose
names are then `{$key}`. `grepum req check` reports what can't be read, by line.

### Limits

What it doesn't do: a tag is a claim, not proof that the code is right (tests
are), and nothing can point out a law that nobody wrote down. Tags are read in
the languages grepum parses (Python, TypeScript/JavaScript, Rust, Go, C/C++).

grepum's own rules for this feature are in
[`docs/requirements/`](docs/requirements/requirements-engine.md).

## Explore it in a browser

`grepum html` writes one self-contained HTML file: the graph data plus a small
viewer, with no network access and no external scripts, so it works offline and
can be attached to an issue. **Map** shows folders sized by symbol count with
the call traffic between them; **Focus** shows a symbol with its callers on the
left and callees on the right, two steps each way. Search, click to refocus,
scroll to zoom; links like `graph.html#focus=Flask.wsgi_app` reopen a view.

<img src="docs/explainer/html-focus.png" alt="grepum html focus view: Flask.wsgi_app with its caller Flask.__call__ on the left and its callees and their callees on the right, plus a sidebar listing callers and callees." width="840">

## How it works

<img src="docs/explainer/parsed-once.png" alt="Same content, parsed once: 12 file versions across main, feature and v1.2 reduce to 5 unique contents by git id, each parsed once into a shared cache." width="840">

<img src="docs/explainer/worktrees.png" alt="Worktrees share one cache: main, feature, fix and a new worktree all use one shared cache of files and graphs; each keeps only its own edits. A new worktree re-links and never re-parses. 4 worktrees: 0.2-0.3 s vs 7-18 s." width="840">

```
<git-common-dir>/grepum/<ver>/blobs/ab/<oid>.<lang>   L1: facts per file content   (shared by all worktrees)
<git-common-dir>/grepum/<ver>/trees/<tree>.graph      L2: resolved graph per tree  (shared)
<git-dir>/grepum/<ver>/overlay.graph                  L3: this worktree's dirty state (private)
```

1. **L1, facts by blob.** Each file is parsed with tree-sitter into definitions
   (including fields), calls, type uses, member accesses, imports and type
   bindings. Facts depend only on content, so
   they're keyed by the blob id git already computed. A file that's identical
   in ten worktrees or a hundred commits is parsed once.
2. **L2, graph by tree.** Cross-file resolution (imports, re-exports, receiver
   types, return types, inheritance) produces the linked graph, keyed by tree
   id. Any commit with the same content reuses it; any commit can be indexed
   without being checked out.
3. **L3, overlay.** `git status` (via the index's stat cache) finds edited
   files; only those are hashed and parsed, then the graph is re-linked. The
   overlay is keyed by the exact dirty state and lives in the worktree's
   private git dir.

Markdown files take the same path: sections, requirements and links are facts
per blob, linked per tree, but kept apart from the code graph, so they never
show up in or change the result of a code query.

The 50 most recently used graphs are kept; older ones are relinked from L1 in
milliseconds when asked for. Caches of other grepum versions go after 14 idle
days, and `grepum clear` removes everything, in every worktree.

<img src="docs/explainer/history.png" alt="History without checkout: across a timeline of commits only the changed file versions are read, and one symbol's lifeline shows it added, changed, moved and deleted. grepum log &lt;symbol&gt;." width="840">

**History.** `git log --raw` lists the old and new blob ids of every file a
commit touched, without reading any contents. Each definition in L1 carries a
whitespace-insensitive fingerprint of its body, so comparing a commit's
before/after facts gives added, modified, moved and removed symbols. Old
versions mostly share blobs, so only never-seen versions are parsed, and each
commit's result is cached by commit id. On flask's 2,283 first-parent commits
the first `grepum log` takes ~1.2 s and later ones ~60 ms, following
`Flask.wsgi_app` back to its 2010 origin in `flask.py` across two file moves.

Resolution is conservative. Edges are `exact` when proven by scope, imports
or types, `inferred` when the name is globally unique, and dropped when
ambiguous. Receivers whose type is known to be external (`app: Express`,
`rows: list`) are never linked to a same-named local method.

`grepum refs` adds type uses, member accesses and functions used as values
(callbacks, entries of a list or object) to calls, by the same rules
and without guessing: `x.line` links only when `x`'s type is known (a
parameter, `self`, a typed field or variable, C++'s implicit `this->`), and a
type name links only to what the file can see (its own types, imports, its Go
package; for C++ also a project-unique name). Loop variables and untyped
receivers aren't typed yet, so treat an empty or short list like `callers`:
not proof there are no other uses.

## C++ and Unreal Engine

- Header prototypes and out-of-line definitions (`void AFoo::Bar()`) are
  linked: calls land on the definition, `#include "x/y.h"` resolves by
  path suffix.
- Calls inside methods resolve through the class and its bases (implicit
  `this`), `Super::` goes to the parent class, `ns::Func()` to namespaces.
- Unreal macros (`ARENA_API`, `UCLASS(...)`, `UFUNCTION(...)`,
  `GENERATED_BODY()`, `DECLARE_*_DELEGATE*`) are blanked before parsing, with
  line numbers preserved, and reflection specifiers are kept as tags.
- `Server`/`Client`/`NetMulticast` RPCs and `BlueprintNativeEvent`s route to
  `<Name>_Implementation`. `BindAction`/`AddDynamic`/`SetTimer` with
  `&AFoo::Bar` count as calls. `Cast<T>`, `NewObject<T>`, `SpawnActor<T>`,
  `GetSubsystem<T>`, `TObjectPtr<T>` and similar wrappers type their results.

## Claude Code

`grepum install claude` installs two skills (`grepum` for code,
`grepum-requirements` for rules), a read-only `code-navigator` subagent and a
session-start hook, which also tells Claude when a repository has requirements. Your existing `settings.json` is merged,
not replaced, and `uninstall` restores it. The same files are packaged as a
plugin in `integrations/claude-code/`; see its README.

For other agents, add this to the project's `AGENTS.md`:

```markdown
The rules this system must follow are requirements, searched with `grepum req`.
Before changing behaviour run `grepum req list` and `grepum req find <words>`.
Tag code and tests with the rule they carry out, and finish with
`grepum req check <area>`. `grepum req guide` explains the format.
```

## Benchmarks

<img src="docs/explainer/benchmarks.png" alt="Benchmarks, grepum vs graphify, median of 5 open-source repos: 26x faster cold index, 44x faster re-index after an edit, 41x faster for 4 new worktrees, 36x less disk." width="840">

grepum against [graphify](https://github.com/Graphify-Labs/graphify) (`graphify update .`,
AST only) through the same worktree workflow, on two sets of projects.

### Real repositories

Five open-source repos, one per language, cloned at a pinned tag:
[flask](https://github.com/pallets/flask) 3.1.3,
[hono](https://github.com/honojs/hono) v4.13.19,
[ripgrep](https://github.com/BurntSushi/ripgrep) 15.2.0,
[fzf](https://github.com/junegunn/fzf) v0.75.0 and
[leveldb](https://github.com/google/leveldb) 1.23.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmark/charts/real-speed-dark.svg">
  <img alt="Real repositories: grepum indexes 18-32x faster cold, 37-65x faster after editing one file, 34-58x faster across 4 new worktrees, and uses 18-63x less disk than graphify" src="benchmark/charts/real-speed-light.svg" width="840">
</picture>

There is no ground truth for real code, so these runs measure speed and disk
only. Call-edge counts are in the results table.

### Synthetic projects with a known call graph

Three generated projects (TypeScript, Python, Unreal Engine 5 C++) where every
call is recorded, so accuracy can be scored.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmark/charts/synthetic-speed-dark.svg">
  <img alt="Synthetic projects: grepum indexes 19-26x faster cold, 34-59x faster after an edit, 35-48x faster across 4 worktrees, and uses 26-50x less disk" src="benchmark/charts/synthetic-speed-light.svg" width="840">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmark/charts/synthetic-accuracy-dark.svg">
  <img alt="Call-edge recall: grepum 99.3-100%, graphify 40.5-92.2%. Precision: grepum 100% on all three projects, graphify 100%, 100% and 86.6%" src="benchmark/charts/synthetic-accuracy-light.svg" width="840">
</picture>

Caveat: the same author wrote the generator and the resolver, and the
resolver was tuned against these projects. They use common idioms, but treat
the accuracy numbers as a regression suite, not proof of accuracy on real code.

### TypeScript checked against the TypeScript compiler

Real code has no recorded call graph, but for TypeScript the compiler's type
checker can say what every call, `new` and `<Component />` resolves to. Calls
into libraries are left out, as are test files.

| repo | calls tsc resolves | grepum finds (recall) | grepum's links that are right (precision) |
|---|---|---|---|
| [hono](https://github.com/honojs/hono) v4.13.19 | 890 | 91.9% | 98.7% |
| [excalidraw](https://github.com/excalidraw/excalidraw) v0.18.0 (React) | 5,242 | 97.1% | 98.2% |

Most remaining misses need type inference grepum doesn't do: a handler whose
parameter is typed only by context (`app.get('/', (c) => c.json())`), or a
function pulled out of a hook's return value (`const { t } = useI18n()`).
On excalidraw, 74 of the "wrong" links are components wrapped in `memo` or
`forwardRef` that tsc reports as variables rather than functions.
`benchmark/ts/run.sh` reproduces this.

### Compared with plain grep

What an agent reads to answer common questions, with grepum and the way it
works without it: `git grep -n -w <name>` (the same matches and output as
`rg -n -w`), then reading the files it found, whole (as a file-read tool does,
up to 2,000 lines). 50 sampled questions per repo, about functions picked at
random; tokens are estimated as bytes / 4 on both sides, and file reads are
counted without the line numbers a read tool adds, which favours grep.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmark/charts/vs-grep-tokens-dark.svg">
  <img alt="Tokens per question, grepum vs grep and reading files, on five real repos: who calls X 1.4-8.3x fewer; who calls X with their code 7-159x fewer; read one function 61-191x fewer; what's in this file 5-11x fewer" src="benchmark/charts/vs-grep-tokens-light.svg" width="840">
</picture>

- **Read one function**: `grepum show` costs 64-90 tokens; finding it with
  grep and reading its file costs 4.3k-16k. Even a careful agent that reads
  only 60 lines from the definition spends 5-19x more than `show`, and on fzf
  misses the end of 8% of functions.
- **Who calls X, with their code**: `grepum callers X | grepum show -` versus
  grep plus reading every file it hit: 7-159x fewer tokens, and 1 tool call
  instead of a median 3-10.
- **What's in this file**: `grepum outline` is 5-11x smaller than the file.
- **Who calls X** (the list alone) is closest: grep's output is short when a
  name is rare. The difference is in what the answer means:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="benchmark/charts/vs-grep-accuracy-dark.svg">
  <img alt="Who calls X, checked against the true callers. Recall: grepum 100% on the synthetic projects and 88.8% on hono; grep 94.7-100% and 98.8%. Precision: grepum 97.3-100%, grep 3.6-26.9%" src="benchmark/charts/vs-grep-accuracy-light.svg" width="840">
</picture>

grep's answer here is the function around each matching line, after dropping
definitions, imports and comments. It finds nearly every caller, because
calls are spelled with the name, but most of what it returns isn't one:
other types' methods of the same name, variables, strings. Telling them apart
means reading the code, which is the token cost above. grepum's list is
almost all real callers; on hono it misses 11% that the compiler sees,
mostly calls on values typed only by context (`(c) => c.get(...)`). A name
search can't miss those, so for a rename, check grepum's answer with grep. A
single grep call is faster (8-15 ms against grepum's 23-39 ms).

### Requirements

Generated payroll rules, 60 sampled questions per size; tokens as above
([method and all numbers](benchmark/results/requirements.md)):

| rules | find a rule: `req find` | grep + read the right file | see what's stale: `req check` | grep all tags and ids |
|---:|---:|---:|---:|---:|
| 100 | 548 | 740 | 1,216 | 1,815 |
| 400 | 563 | 2,270 | 1,267 | 7,370 |
| 1,200 | 602 | 6,646 | 1,340 | 23,597 |
| 2,100 | 602 | 11,020 | 1,316 | 41,373 |

The rule asked for was the first hit in 236 of 240 searches. `req impact` found
exactly the right dependents every time in one call; grep needs a call per rule
(2-3, at most 11) and reads slightly less. Every command takes under 45 ms.

**With agents, it made no difference on a small task.** Claude Sonnet 5.5 built
a feature governed by 15 of 1,200 rules and adapted code to a changed rule,
three times with grepum and three times with grep and file reads. All runs
passed all 24 hidden checks, with about the same tokens (73k each), after a
first round in which grepum cost 16% more and we changed `req list` because of
it. [Details and the agents' own verdicts](benchmark/results/requirements-agents.md).
Rules that sit in well-named files are easy to find without a tool; expect the
benefit to come from size, changes over time and `req check` in CI.

### Running it

```
cargo build --release
python3 benchmark/generate.py   # writes the synthetic projects + ground truth (not committed)
python3 benchmark/bench.py --graphify $(which graphify)   # --set synthetic|real|all
python3 benchmark/vs_grep.py    # grepum vs grep (hono's callers are scored if benchmark/ts/run.sh ran first)
python3 benchmark/requirements.py   # grepum req vs grep on 100-2,100 generated rules
python3 benchmark/charts.py     # redraws the charts above
```

Real repos are shallow-cloned into `benchmark/repos/` (gitignored) on first
use; the list and tags are in [`benchmark/real_repos.json`](benchmark/real_repos.json).
Full numbers, including warm re-index, query latency and edge counts, are in
[`benchmark/results/`](benchmark/results/), and every run is kept in
[`benchmark/results/runs/`](benchmark/results/runs/) with the machine, commit
and tool versions.

## Status

MVP. Known gaps and planned work are in [ROADMAP.md](ROADMAP.md).

## Working on grepum

[AGENTS.md](AGENTS.md) describes the code's structure and what has to change
together, for people and coding agents.

## Releasing

Bump `version` in `Cargo.toml`, commit, then tag and push:

```
git tag v0.2.0 && git push origin v0.2.0
```

Every release first runs the dependency audit ([`deny.toml`](deny.toml), via
`cargo deny check`): RustSec advisories, licenses compatible with MIT, banned
crates and unknown sources. It also enforces a 5-day dependency cooldown: no
crates.io version published less than 5 days ago may be in `Cargo.lock`
([`.github/scripts/crate-age.py`](.github/scripts/crate-age.py)), so a
compromised release has time to be caught and yanked first. Cargo 1.100+ applies
the same window when resolving (`registry.global-min-publish-age` in
[`.cargo/config.toml`](.cargo/config.toml)), so `cargo update` only picks
versions that will pass. If any check fails, nothing is built or published.
The same audit runs on dependency changes and weekly.

The `Release` workflow (generated by [dist](https://opensource.axo.dev/cargo-dist/);
regenerate with `dist generate` after editing `dist-workspace.toml`) builds all
targets and publishes a GitHub Release with the binaries and installers.

## License

MIT
