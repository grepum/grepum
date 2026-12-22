mod extract;
mod facts;
mod git;
mod git_hooks;
mod graph;
mod history;
mod html;
mod install;
mod lang;
mod outline;
mod paths;
mod query;
mod refs;
mod show;
mod snapshot;
mod spec;
mod store;
mod upgrade;

use anyhow::{bail, Result};
use clap::{Parser, Subcommand};
use git::Repo;
use snapshot::Snapshot;
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use store::Store;

#[derive(Parser)]
#[command(name = "grepum", version, about = "A code graph woven into git. Shared across worktrees, queryable at any revision.")]
struct Cli {
    /// Run as if started in this directory.
    #[arg(short = 'C', global = true)]
    dir: Option<PathBuf>,
    /// Query a revision instead of the current worktree state.
    #[arg(long, global = true)]
    rev: Option<String>,
    /// Machine-readable output.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Build (or refresh) the graph for the worktree or --rev.
    Index {
        #[arg(long)]
        rebuild: bool,
        #[arg(long, short)]
        quiet: bool,
    },
    /// Show what the graph is built from and how big the cache is.
    Status,
    /// Short orientation for an agent's context: size, languages, most-called symbols, uncommitted changes.
    Summary {
        #[arg(short, long, default_value_t = 8)]
        top: usize,
    },
    /// Ranked symbol search.
    Find {
        query: Vec<String>,
        #[arg(short, long, default_value_t = 15)]
        limit: usize,
        /// Also search symbols that were deleted in the history of HEAD (or --rev).
        #[arg(long)]
        history: bool,
    },
    /// History of a symbol: the commits that added, modified, moved or removed it.
    Log {
        symbol: String,
        /// Show at most this many events.
        #[arg(short = 'n', long, default_value_t = 30)]
        limit: usize,
        /// Only look at the newest N commits.
        #[arg(long)]
        max_commits: Option<usize>,
    },
    /// Who calls this symbol (transitively with --depth).
    Callers {
        symbol: String,
        #[arg(short, long, default_value_t = 1)]
        depth: u32,
    },
    /// What this symbol calls.
    Callees {
        symbol: String,
        #[arg(short, long, default_value_t = 1)]
        depth: u32,
    },
    /// Every place that uses a symbol: calls, constructions, subclasses, type uses
    /// and member reads/writes, one line per site with its code (pipes into `show -`).
    Refs {
        symbol: String,
        /// Only these uses, comma-separated: call, new, inherit, type, field, value.
        #[arg(short = 'k', long, value_delimiter = ',')]
        kind: Vec<String>,
    },
    /// Print a definition's source, as far as its syntax reaches, with its doc comment,
    /// attributes and decorators. `-` reads targets from stdin: any `path:line`
    /// (grepum output, `rg -n`) names the definition around that line.
    Show {
        /// Symbols, `path:line`s, or `-` for stdin.
        #[arg(required = true)]
        targets: Vec<String>,
        /// Longer definitions keep their first and last lines; 0 shows everything.
        #[arg(long, default_value_t = 200)]
        max_lines: usize,
        /// Leave out line numbers.
        #[arg(short = 'N', long)]
        no_line_numbers: bool,
        /// Also show what each definition calls (one level).
        #[arg(long)]
        callees: bool,
        /// Most definitions one name may expand to (overloads, same name in many files).
        #[arg(short = 'n', long, default_value_t = 10)]
        limit: usize,
    },
    /// Table of contents of files, directories or types: each definition's line range,
    /// signature and caller count, without bodies. Pick one, then `show path:line`.
    Outline {
        /// Files, directories, `path:line`s (`rg -n` output), symbols (a type lists its
        /// members), or `-` for stdin.
        #[arg(required = true)]
        targets: Vec<String>,
        /// Nesting levels to show (1 = top level only); 0 shows all.
        #[arg(short = 'd', long, default_value_t = 0)]
        depth: usize,
        /// Most definitions one name may expand to.
        #[arg(short = 'n', long, default_value_t = 10)]
        limit: usize,
    },
    /// Requirements: the rules the system must follow, written in Markdown and
    /// linked to code and tests. `grepum req guide` shows the format.
    Req {
        #[command(subcommand)]
        cmd: ReqCmd,
    },
    /// Documentation: search the repository's other Markdown (plans, decisions, guides).
    Doc {
        #[command(subcommand)]
        cmd: DocCmd,
    },
    /// Compact neighbourhood of the best matches, sized for an agent prompt.
    Context {
        query: Vec<String>,
        #[arg(short = 'n', long, default_value_t = 5)]
        symbols: usize,
    },
    /// Structural diff: symbols and call edges added/removed between two states.
    Diff {
        from: String,
        /// Defaults to the current worktree (including uncommitted edits).
        to: Option<String>,
    },
    /// Dump the whole graph as JSON.
    Export,
    /// Set up an integration: `claude` (skill + code-navigator agent + session hook) or `git-hooks`.
    Install {
        target: Target,
        /// Claude Code: `user` (~/.claude, all projects) or `project` (./.claude, commit to share).
        #[arg(long, value_enum, default_value_t = install::Scope::User)]
        scope: install::Scope,
        /// Overwrite skill/agent files that weren't written by grepum.
        #[arg(long)]
        force: bool,
        /// Show what would change without writing anything.
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove an integration installed with `install`.
    Uninstall {
        target: Target,
        #[arg(long, value_enum, default_value_t = install::Scope::User)]
        scope: install::Scope,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        dry_run: bool,
    },
    /// Install git hooks that keep the graph warm after commit/checkout/merge/rewrite.
    Hooks {
        #[arg(value_parser = ["install", "uninstall"])]
        action: String,
        /// Install even into a hooks directory that is part of the working tree.
        #[arg(long)]
        force: bool,
    },
    /// Write a self-contained HTML page to explore the graph (map + call neighbourhoods).
    Html {
        /// Open this symbol's call neighbourhood first.
        symbol: Option<String>,
        /// Where to write the page (default: inside this worktree's git dir).
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Open it in the default browser.
        #[arg(long)]
        open: bool,
    },
    /// Delete all cached data for this repository.
    Clear,
    /// Update grepum to the latest release (for installs made by the release installer).
    Upgrade {
        /// Only report whether a newer release exists.
        #[arg(long)]
        check: bool,
        /// Reinstall even when already up to date.
        #[arg(long)]
        force: bool,
    },
    /// Print the facts extracted from one file (no git needed). For debugging extractors.
    #[command(hide = true)]
    Facts { file: PathBuf },
}

#[derive(Subcommand)]
enum ReqCmd {
    /// Search requirements by meaning-carrying words; prints each rule's sentence and coverage.
    Find {
        #[arg(required = true)]
        query: Vec<String>,
        #[arg(short, long, default_value_t = 8)]
        limit: usize,
        /// Only rules that apply on this day (YYYY-MM-DD).
        #[arg(long)]
        on: Option<String>,
        /// Leave out rules with this word in their name or title (repeatable): `--not apprentices`.
        #[arg(long)]
        not: Vec<String>,
        /// Only rules whose current revision nobody has reviewed (`Reviewed:`).
        #[arg(long)]
        unreviewed: bool,
    },
    /// The requirements of one or more areas (`payroll.overtime`), each with its
    /// sentence; without an area, one line each. Large sets are summed up by area.
    List {
        areas: Vec<String>,
        /// One line per requirement, however many there are.
        #[arg(long)]
        all: bool,
        /// Leave out rules with this word in their name or title (repeatable): `--not apprentices`.
        #[arg(long)]
        not: Vec<String>,
        /// Only rules whose current revision nobody has reviewed (`Reviewed:`).
        #[arg(long)]
        unreviewed: bool,
        /// Only rules that apply on this day (YYYY-MM-DD).
        #[arg(long)]
        on: Option<String>,
    },
    /// What a change to a requirement affects: the requirements that depend on it, with their code and tests, and what uses that code.
    Impact {
        #[arg(required = true)]
        ids: Vec<String>,
    },
    /// Find rules without code or tests, stale tags, broken references and malformed requirements. Exits 1 on errors.
    Check {
        areas: Vec<String>,
        /// Every active rule needs a review of its current revision (`Reviewed:`).
        #[arg(long)]
        reviewed: bool,
    },
    /// How to write, link and change requirements.
    Guide,
}

#[derive(Subcommand)]
enum DocCmd {
    /// Search Markdown sections that aren't requirements.
    Find {
        #[arg(required = true)]
        query: Vec<String>,
        #[arg(short, long, default_value_t = 8)]
        limit: usize,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum Target {
    /// Claude Code skill, subagent and SessionStart hook.
    Claude,
    /// post-commit/checkout/merge/rewrite hooks in this repository.
    GitHooks,
}

fn snapshot(repo: &Repo, store: &Store, rev: Option<&str>, rebuild: bool) -> Result<Snapshot> {
    match rev {
        Some(r) => snapshot::for_rev(repo, store, r, rebuild),
        None => snapshot::for_worktree(repo, store, rebuild),
    }
}

/// Targets with `-` replaced by the non-empty lines of stdin, and whether stdin was read.
fn with_stdin(targets: Vec<String>) -> (Vec<String>, bool) {
    let piped = targets.iter().any(|t| t == "-");
    let mut args = vec![];
    for t in targets {
        if t == "-" {
            // Lossy: PowerShell may pipe text in the system's code page.
            let mut bytes = vec![];
            let _ = io::stdin().lock().read_to_end(&mut bytes);
            let text = String::from_utf8_lossy(&bytes);
            args.extend(text.trim_start_matches(paths::BOM).lines().filter(|l| !l.trim().is_empty()).map(str::to_string));
        } else {
            args.push(t);
        }
    }
    (args, piped)
}

/// The requirements and document sections named by `args` (`req~name[~rev]`, a
/// requirement's bare name when no symbol has it, `file.md:12`), and the other args.
fn spec_targets(g: &graph::Graph, toplevel: &Path, args: Vec<String>) -> Result<(Vec<u32>, Vec<String>)> {
    let (mut items, mut rest) = (vec![], vec![]);
    for arg in args {
        let a = arg.trim();
        if a.starts_with(spec::id::PREFIX) && !a.contains(char::is_whitespace) {
            items.extend(requirement(g, a)?);
            continue;
        }
        let place = paths::relative(a, toplevel).split_whitespace().find_map(|t| {
            let (path, line) = t.trim_start_matches("./").split_once(':')?;
            let digits: String = line.chars().take_while(|c| c.is_ascii_digit()).collect();
            g.spec.at_line(g.spec.file(path)?, digits.parse().ok()?)
        });
        if let Some(i) = place {
            items.push(i);
        } else if query::resolve_symbol(g, a).is_empty() {
            match spec::id::parse_query(a).map(|r| g.spec.resolve(&r)).filter(|v| !v.is_empty()) {
                Some(v) => items.extend(v),
                None => rest.push(arg),
            }
        } else {
            rest.push(arg);
        }
    }
    let mut seen = std::collections::HashSet::new();
    items.retain(|i| seen.insert(*i));
    Ok((items, rest))
}

/// The revisions of a requirement as named by the user.
fn requirement(g: &graph::Graph, name: &str) -> Result<Vec<u32>> {
    let Some(r) = spec::id::parse_query(name) else { bail!("{name:?} isn't a requirement id (`req~area.rule~1`)") };
    let found = g.spec.resolve(&r);
    if !found.is_empty() {
        return Ok(found);
    }
    let ids = |v: Vec<u32>| v.into_iter().filter_map(|i| g.spec.req(i)).map(|r| r.id()).collect::<Vec<_>>();
    let other = ids(g.spec.resolve(&facts::ReqRef { rev: None, ..r.clone() }));
    if !other.is_empty() {
        bail!("no revision {} of req~{}; there is {}", r.rev.unwrap_or(0), r.name, other.join(", "));
    }
    let wanted = query::words(&r.name);
    let mut near: Vec<(usize, u32)> =
        g.spec.reqs().map(|(i, q)| (query::words(&q.name).iter().filter(|w| wanted.contains(w)).count(), i)).filter(|(n, _)| *n > 0).collect();
    near.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    match near.is_empty() {
        true => bail!("no requirement req~{} (try `grepum req find <words>` or `grepum req list`)", r.name),
        false => bail!("no requirement req~{}; did you mean:\n  {}", r.name, ids(near.into_iter().take(5).map(|(_, i)| i).collect()).join("\n  ")),
    }
}

fn day(on: Option<&str>) -> Result<Option<String>> {
    on.map(|d| spec::markdown::parse_date(d).ok_or_else(|| anyhow::anyhow!("--on {d:?} isn't a date (YYYY-MM-DD)"))).transpose()
}

/// Deleted symbols ranked by how well their names match the query words.
fn rank_deleted<'a>(gone: &[&'a history::Event], q: &str, limit: usize) -> Vec<&'a history::Event> {
    let qt: Vec<String> = q.split_whitespace().flat_map(query::words).collect();
    let mut scored: Vec<(f64, usize)> = gone
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let toks = query::words(&e.qual);
            let mut s = 0.0;
            let mut hit = 0;
            for t in &qt {
                let best = toks
                    .iter()
                    .map(|x| if x == t { 1.0 } else if x.starts_with(t.as_str()) { 0.6 } else if x.contains(t.as_str()) { 0.3 } else { 0.0 })
                    .fold(0.0, f64::max);
                if best > 0.0 {
                    hit += 1;
                }
                s += best;
            }
            (hit > 0).then(|| (s * (hit as f64 / qt.len() as f64).powi(2), i))
        })
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap().then(a.1.cmp(&b.1)));
    scored.into_iter().take(limit).map(|(_, i)| gone[i]).collect()
}

/// UTC date of a unix timestamp (civil-from-days, no date library needed).
fn date(ts: i64) -> String {
    let z = ts.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { format!("{}…", s.chars().take(n - 1).collect::<String>()) }
}

fn print_json(out: &mut impl Write, v: &serde_json::Value) -> Result<()> {
    serde_json::to_writer_pretty(&mut *out, v)?;
    writeln!(out)?;
    Ok(())
}

fn is_broken_pipe(err: &anyhow::Error) -> bool {
    err.chain().any(|c| {
        c.downcast_ref::<io::Error>().is_some_and(|e| e.kind() == io::ErrorKind::BrokenPipe)
            || c.downcast_ref::<serde_json::Error>().and_then(|e| e.io_error_kind()) == Some(io::ErrorKind::BrokenPipe)
    })
}

fn main() -> Result<()> {
    match run() {
        Ok(()) => Ok(()),
        Err(e) if is_broken_pipe(&e) => Ok(()),
        Err(e) => Err(e),
    }
}

fn run() -> Result<()> {
    let mut out = BufWriter::new(io::stdout());
    run_cmd(&mut out)?;
    out.flush()?;
    Ok(())
}

fn run_cmd(out: &mut impl Write) -> Result<()> {
    let cli = Cli::parse();
    rayon::ThreadPoolBuilder::new().stack_size(16 << 20).build_global().ok();
    if let Cmd::Req { cmd: ReqCmd::Guide } = &cli.cmd {
        write!(out, "{}", include_str!("spec/guide.txt"))?;
        return Ok(());
    }
    if let Cmd::Facts { file } = &cli.cmd {
        let lang = facts::Lang::from_path(&file.to_string_lossy()).ok_or_else(|| anyhow::anyhow!("unsupported file type"))?;
        let f = extract::extract(lang, &std::fs::read(file)?);
        serde_json::to_writer_pretty(&mut *out, &f)?;
        writeln!(out)?;
        return Ok(());
    }
    let cwd = match &cli.dir {
        Some(d) => d.clone(),
        None => std::env::current_dir()?,
    };
    match cli.cmd {
        Cmd::Upgrade { check, force } => return upgrade::run(out, &upgrade::Options { check, force }),
        Cmd::Install { target: Target::Claude, scope, force, dry_run } => {
            return install::install_claude(out, &cwd, &install::Options { scope, force, dry_run });
        }
        Cmd::Uninstall { target: Target::Claude, scope, force, dry_run } => {
            return install::uninstall_claude(out, &cwd, &install::Options { scope, force, dry_run });
        }
        _ => {}
    }
    let repo = Repo::discover(&cwd)?;
    let store = Store::open(&repo);
    let rev = cli.rev.as_deref();

    match cli.cmd {
        Cmd::Index { rebuild, quiet } => {
            let s = snapshot(&repo, &store, rev, rebuild)?;
            let (edges, references) = s.graph.edge_counts();
            if cli.json {
                let st = &s.graph.stats;
                print_json(out, &serde_json::json!({
                    "label": s.label, "source": s.report.source, "files": s.graph.files.len(), "defs": s.graph.defs.len(),
                    "edges": edges, "references": references, "facts_cached": s.report.facts_cached, "facts_extracted": s.report.facts_extracted,
                    "ms": s.report.ms, "refs": st.refs, "exact": st.exact, "inferred": st.inferred,
                }))?;
            } else if !quiet {
                let r = &s.report;
                writeln!(out, "{}", s.label)?;
                writeln!(
                    out,
                    "  {} files, {} symbols, {edges} edges, {references} references  [{}; {} facts reused, {} extracted]  {:.1} ms",
                    s.graph.files.len(), s.graph.defs.len(), r.source, r.facts_cached, r.facts_extracted, r.ms
                )?;
                let st = &s.graph.stats;
                if st.refs > 0 {
                    writeln!(
                        out,
                        "  calls: {} exact, {} inferred, {} ambiguous (dropped), {} external/unknown",
                        st.exact, st.inferred, st.ambiguous, st.unresolved
                    )?;
                }
                if st.uses > 0 {
                    writeln!(out, "  type uses and member accesses: {} linked, {} external/unknown", st.uses_linked, st.uses - st.uses_linked)?;
                }
            }
        }
        Cmd::Status => {
            let (shared, local) = store.disk_usage();
            let s = snapshot(&repo, &store, rev, false)?;
            writeln!(out, "worktree      {}", repo.toplevel.display())?;
            let (edges, references) = s.graph.edge_counts();
            writeln!(
                out,
                "graph         {}  ({} files, {} symbols, {edges} edges, {references} references, {})",
                s.label, s.graph.files.len(), s.graph.defs.len(), s.report.source
            )?;
            writeln!(out, "shared cache  {}  ({:.1} KiB, all worktrees)", store.shared.display(), shared as f64 / 1024.0)?;
            writeln!(out, "local cache   {}  ({:.1} KiB, this worktree)", store.local.display(), local as f64 / 1024.0)?;
        }
        Cmd::Summary { top } => {
            let s = snapshot(&repo, &store, rev, false)?;
            let g = &s.graph;
            let mut langs: std::collections::BTreeMap<String, usize> = Default::default();
            for f in &g.files {
                *langs.entry(format!("{:?}", f.lang)).or_default() += 1;
            }
            let langs: Vec<String> = langs.iter().map(|(l, n)| format!("{l} {n}")).collect();
            writeln!(out, "grepum code graph: {}", s.label)?;
            writeln!(out, "  {} files ({}), {} symbols, {} call/inherit edges", g.files.len(), langs.join(", "), g.defs.len(), g.edge_counts().0)?;
            let idx = query::Index::new(g);
            let mut hubs: Vec<(usize, u32)> = idx
                .incoming
                .iter()
                .map(|(d, v)| (v.iter().filter(|e| g.edges[**e].kind == graph::EdgeKind::Call).count(), *d))
                .filter(|(n, _)| *n > 0)
                .collect();
            hubs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            let hubs: Vec<String> = hubs.iter().take(top).map(|(n, d)| format!("{} ({n})", g.defs[*d as usize].qual)).collect();
            if !hubs.is_empty() {
                writeln!(out, "  most-called: {}", hubs.join(", "))?;
            }
            if let Some(line) = spec::query::summary(&g.spec) {
                writeln!(out, "  {line}")?;
                writeln!(out, "  before changing behaviour, look up the rule: grepum req list | req find <words> | show <req id> | req check")?;
            }
            writeln!(out, "  query it: grepum find <words> | callers <Symbol> | callees <Symbol> | context <words> | diff <rev>")?;
        }
        Cmd::Find { query, limit, history } => {
            let s = snapshot(&repo, &store, rev, false)?;
            let idx = query::Index::new(&s.graph);
            let hits = query::find(&s.graph, &idx, &query.join(" "), limit);
            if cli.json {
                print_json(out, &serde_json::Value::Array(
                    hits.iter()
                        .map(|(sc, d)| {
                            let def = &s.graph.defs[*d as usize];
                            serde_json::json!({"symbol": def.qual, "kind": def.kind.label(), "at": query::loc(&s.graph, *d), "score": sc})
                        })
                        .collect(),
                ))?;
            } else {
                if hits.is_empty() {
                    let reqs: Vec<u32> = s.graph.spec.reqs().map(|(i, _)| i).collect();
                    let n = spec::query::search(&s.graph.spec, &mut spec::query::Text::new(&repo, rev), &reqs, &query.join(" "), usize::MAX).len();
                    if n > 0 {
                        writeln!(out, "no code matches; {n} requirement(s) do: grepum req find {}", query.join(" "))?;
                    }
                }
                for (_, d) in hits {
                    let def = &s.graph.defs[d as usize];
                    let tags = if def.attrs.is_empty() { String::new() } else { format!("  [{}]", def.attrs.join(", ")) };
                    writeln!(out, "{:<9} {:<40} {}{tags}", def.kind.label(), def.qual, query::loc(&s.graph, d))?;
                }
            }
            if history {
                let t = std::time::Instant::now();
                let h = history::scan(&repo, &store, rev.unwrap_or("HEAD"), None)?;
                let current: std::collections::HashSet<String> =
                    s.graph.defs.iter().filter(|d| !d.decl).map(|d| d.qual.clone()).collect();
                let gone = history::deleted(&h, &current);
                let ranked = rank_deleted(&gone, &query.join(" "), limit);
                if cli.json {
                    print_json(out, &serde_json::json!({"deleted": ranked}))?;
                } else {
                    writeln!(out)?;
                    if ranked.is_empty() {
                        writeln!(out, "no deleted symbols match ({} commits searched)", h.commits)?;
                    } else {
                        writeln!(out, "deleted symbols ({} commits searched in {:.0} ms):", h.commits, t.elapsed().as_secs_f64() * 1e3)?;
                        for e in ranked {
                            let short = &e.commit[..10.min(e.commit.len())];
                            writeln!(
                                out,
                                "{:<9} {:<40} {}:{}  removed {} in {short}  (git show {short}~:{})",
                                e.kind, e.qual, e.path, e.line, date(e.time), e.path
                            )?;
                        }
                    }
                }
            }
        }
        Cmd::Log { ref symbol, limit, max_commits } => {
            let t = std::time::Instant::now();
            let h = history::scan(&repo, &store, rev.unwrap_or("HEAD"), max_commits)?;
            let hits: Vec<&history::Event> = h.events.iter().filter(|e| history::matches(e, symbol)).take(limit).collect();
            if cli.json {
                print_json(out, &serde_json::json!({"symbol": symbol, "commits_searched": h.commits, "events": hits}))?;
            } else {
                if hits.is_empty() {
                    writeln!(out, "no history for {symbol} in {} commits", h.commits)?;
                    // How a JSON file reads depends on grepum.json, so its rules aren't in the per-file facts.
                    let spec = snapshot(&repo, &store, rev, false)?.graph.spec;
                    let named = spec::id::parse_query(symbol).map(|r| spec.resolve(&r)).unwrap_or_default();
                    for i in named.into_iter().filter(|i| spec.is_data(*i)) {
                        let it = &spec.items[i as usize];
                        let (path, s) = (&spec.files[it.file as usize].path, &it.section);
                        writeln!(out, "rules in JSON aren't tracked by `log`; try: git log -L {},{}:{path}", s.line, s.end_line)?;
                    }
                }
                for e in &hits {
                    let from = e.from.as_ref().map(|f| format!(" (from {f})")).unwrap_or_default();
                    writeln!(
                        out,
                        "{}  {}  {:<8}  {:<6} {}  {}:{}{from}  {}",
                        date(e.time), &e.commit[..10.min(e.commit.len())], e.change.label(), e.kind, e.qual, e.path, e.line,
                        truncate(&e.subject, 60)
                    )?;
                }
                eprintln!(
                    "{} commits searched in {:.0} ms ({} from cache; {} file versions parsed, {} reused)",
                    h.commits, t.elapsed().as_secs_f64() * 1e3, h.commits_cached, h.parsed, h.cached
                );
            }
        }
        Cmd::Callers { ref symbol, depth } | Cmd::Callees { ref symbol, depth } => {
            let reverse = matches!(cli.cmd, Cmd::Callers { .. });
            let s = snapshot(&repo, &store, rev, false)?;
            let g = &s.graph;
            let starts = query::resolve_symbol(g, symbol);
            let idx = query::Index::new(g);
            if starts.is_empty() {
                // Suggest the closest names instead of making the caller guess again.
                let words = symbol.replace("::", " ").replace(['.', '_'], " ");
                let near: Vec<String> = query::find(g, &idx, &words, 5).into_iter().map(|(_, d)| g.defs[d as usize].qual.clone()).collect();
                if near.is_empty() {
                    bail!("no symbol named {symbol:?} (try `grepum find <words>`)");
                }
                bail!("no symbol named {symbol:?}; did you mean:\n  {}", near.join("\n  "));
            }
            let hops = query::walk(g, &idx, &starts, depth, reverse);
            if cli.json {
                print_json(out, &serde_json::json!({
                    "symbols": starts.iter().map(|d| serde_json::json!({"symbol": g.defs[*d as usize].qual, "at": query::loc(g, *d)})).collect::<Vec<_>>(),
                    if reverse { "callers" } else { "callees" }: query::hops_json(g, &hops),
                }))?;
            } else {
                for d in &starts {
                    writeln!(out, "{} {}  {}", g.defs[*d as usize].kind.label(), g.defs[*d as usize].qual, query::loc(g, *d))?;
                }
                let arrow = if reverse { "<-" } else { "->" };
                for h in &hops {
                    let (n, at) = query::hop_label(g, h);
                    let mark = if h.conf == graph::Conf::Inferred { "  (inferred)" } else { "" };
                    writeln!(out, "{}{arrow} {n}  {at}{mark}", "  ".repeat(h.depth as usize))?;
                }
                if hops.is_empty() {
                    writeln!(out, "  (no {} found)", if reverse { "callers" } else { "callees" })?;
                    if reverse {
                        // A call graph can miss callers (receivers it can't type, macros,
                        // reflection, data-driven dispatch). Don't let this read as "dead code".
                        let name = g.defs[starts[0] as usize].name.as_str();
                        writeln!(out, "  note: not proof it's unused; confirm with a text search, e.g. `rg -w {name}`")?;
                    }
                }
            }
        }
        Cmd::Refs { ref symbol, ref kind } => {
            let only: Vec<refs::Use> = kind
                .iter()
                .map(|k| refs::Use::parse(k.trim()).ok_or_else(|| anyhow::anyhow!("unknown kind {k:?} (call, new, inherit, type, field, value)")))
                .collect::<Result<_>>()?;
            let s = snapshot(&repo, &store, rev, false)?;
            let g = &s.graph;
            let (items, _) = spec_targets(g, &repo.toplevel, vec![symbol.clone()])?;
            if !items.is_empty() {
                let mut text = spec::query::Text::new(&repo, rev);
                if cli.json {
                    print_json(out, &serde_json::Value::Array(items.iter().map(|i| spec::query::refs_json(g, &mut text, *i)).collect()))?;
                } else {
                    items.iter().try_for_each(|i| spec::query::print_refs(out, g, &mut text, *i))?;
                }
                return Ok(());
            }
            let targets = query::resolve_symbol(g, symbol);
            if targets.is_empty() {
                bail!("no symbol named {symbol:?} (try `grepum find <words>`, or `grepum outline <Type>` for its fields)");
            }
            let idx = query::Index::new(g);
            let sites = refs::sites(g, &idx, &targets, &only);
            let mut src = show::Source::new(&repo, rev);
            if cli.json {
                print_json(out, &refs::json(g, &mut src, &targets, &sites))?;
            } else {
                refs::print(out, g, &mut src, &targets, &sites)?;
            }
        }
        Cmd::Show { targets, max_lines, no_line_numbers, callees, limit } => {
            let s = snapshot(&repo, &store, rev, false)?;
            let (args, piped) = with_stdin(targets);
            let (items, args) = spec_targets(&s.graph, &repo.toplevel, args)?;
            let mut text = spec::query::Text::new(&repo, rev);
            let (picked, missing) = show::targets(&s.graph, &repo.toplevel, &args, limit);
            if !piped {
                // Piped text is mostly lines without a location; skipping those is expected.
                for m in &missing {
                    eprintln!("grepum: no definition for {m:?}");
                }
            }
            if picked.defs.is_empty() && items.is_empty() {
                bail!("nothing to show (try `grepum find <words>`)");
            }
            let opts = show::Options { max_lines, line_numbers: !no_line_numbers, callees };
            let mut src = show::Source::new(&repo, rev);
            if cli.json {
                let mut all: Vec<serde_json::Value> = items.iter().map(|i| spec::query::show_json(&s.graph, &mut text, *i)).collect();
                all.extend(show::json(&s.graph, &mut src, &picked, &opts).as_array().cloned().unwrap_or_default());
                print_json(out, &serde_json::Value::Array(all))?;
            } else {
                for (n, i) in items.iter().enumerate() {
                    if n > 0 {
                        writeln!(out)?;
                    }
                    spec::query::print_show(out, &s.graph, &mut text, *i)?;
                }
                if !items.is_empty() && !picked.defs.is_empty() {
                    writeln!(out)?;
                }
                show::print(out, &s.graph, &mut src, &picked, &opts)?;
            }
        }
        Cmd::Outline { targets, depth, limit } => {
            let s = snapshot(&repo, &store, rev, false)?;
            let (args, piped) = with_stdin(targets);
            let as_doc = |a: &str| s.graph.spec.file(paths::relative(a, &repo.toplevel).trim_start_matches("./").split(':').next().unwrap_or(""));
            let (docs, args): (Vec<String>, Vec<String>) = args.into_iter().partition(|a| as_doc(a).is_some());
            let docs: Vec<u32> = docs.iter().filter_map(|a| as_doc(a)).collect();
            if args.is_empty() && !docs.is_empty() && cli.json {
                return print_json(out, &serde_json::Value::Array(docs.iter().map(|f| spec::query::outline_json(&s.graph, *f)).collect()));
            }
            if !cli.json {
                docs.iter().try_for_each(|f| spec::query::print_outline(out, &s.graph, *f))?;
                if args.is_empty() && !docs.is_empty() {
                    return Ok(());
                }
            }
            let (sections, missing) = outline::targets(&s.graph, &repo.toplevel, &args, limit);
            if !piped {
                for m in &missing {
                    eprintln!("grepum: no file, directory or symbol {m:?}");
                }
            }
            if sections.is_empty() {
                bail!("nothing to outline (try `grepum find <words>`)");
            }
            let opts = outline::Options { depth };
            let mut src = show::Source::new(&repo, rev);
            if cli.json {
                print_json(out, &outline::json(&s.graph, &mut src, &sections, &opts))?;
            } else {
                outline::print(out, &s.graph, &mut src, &sections, &opts)?;
            }
        }
        Cmd::Req { cmd } => {
            let s = snapshot(&repo, &store, rev, false)?;
            let g = &s.graph;
            let mut text = spec::query::Text::new(&repo, rev);
            let none = match g.spec.problems.is_empty() {
                true => "no requirements in this repository; `grepum req guide` shows how to write one",
                false => "no requirement could be read; `grepum req check` says why",
            };
            match cmd {
                ReqCmd::Guide => unreachable!(),
                ReqCmd::Find { query, limit, on, not, unreviewed } => {
                    let mut items = spec::query::select(&g.spec, &[], day(on.as_deref())?.as_deref(), &not);
                    items.retain(|i| !unreviewed || g.spec.req(*i).is_some_and(|r| !spec::query::is_reviewed(r)));
                    let q = query.join(" ");
                    let mut hits: Vec<u32> = spec::query::search(&g.spec, &mut text, &items, &q, usize::MAX).into_iter().map(|(_, i)| i).collect();
                    let more = hits.len().saturating_sub(limit);
                    hits.truncate(limit);
                    if cli.json {
                        print_json(out, &serde_json::Value::Array(hits.iter().map(|i| spec::query::req_json(g, *i)).collect()))?;
                    } else if g.spec.reqs().next().is_none() {
                        writeln!(out, "{none}")?;
                    } else if hits.is_empty() {
                        writeln!(out, "no requirement matches {q:?}; `grepum req list` shows all areas")?;
                    } else {
                        spec::query::print_reqs(out, g, &hits)?;
                        if more > 0 {
                            writeln!(out, "{more} weaker match(es) not shown; add words, or -l {}", limit + more)?;
                        }
                    }
                }
                ReqCmd::List { areas, all, on, not, unreviewed } => {
                    let mut items = spec::query::select(&g.spec, &areas, day(on.as_deref())?.as_deref(), &not);
                    items.retain(|i| !unreviewed || g.spec.req(*i).is_some_and(|r| !spec::query::is_reviewed(r)));
                    items.sort_by_key(|i| g.spec.req(*i).map(|r| (r.name.clone(), r.rev)));
                    if cli.json {
                        print_json(out, &serde_json::Value::Array(items.iter().map(|i| spec::query::req_json(g, *i)).collect()))?;
                    } else if items.is_empty() {
                        writeln!(out, "{}", if g.spec.reqs().next().is_none() { none } else { "no requirement matches" })?;
                    } else if !all && items.len() > spec::query::MAX_LIST {
                        spec::query::print_areas(out, g, &items)?;
                    } else if !all && !areas.is_empty() {
                        spec::query::print_reqs(out, g, &items)?;
                    } else {
                        spec::query::print_list(out, g, &items)?;
                    }
                }
                ReqCmd::Impact { ids } => {
                    let mut start = vec![];
                    for id in &ids {
                        for i in requirement(g, id)? {
                            if !start.contains(&i) {
                                start.push(i);
                            }
                        }
                    }
                    if cli.json {
                        print_json(out, &spec::query::impact_json(g, &mut text, &start))?;
                    } else {
                        spec::query::print_impact(out, g, &mut text, &start)?;
                    }
                }
                ReqCmd::Check { areas, reviewed } => {
                    let committed: Option<std::collections::HashSet<String>> = match rev {
                        Some(r) => match repo.tree_of(r)? {
                            Some(t) => Some(repo.ls_tree(&t)?.into_iter().map(|e| e.path).collect()),
                            None => None,
                        },
                        None => None,
                    };
                    let exists = |p: &str| committed.as_ref().map_or_else(|| repo.toplevel.join(p).exists(), |c| c.contains(p));
                    let findings = spec::query::check(g, &areas, reviewed, &exists);
                    if cli.json {
                        print_json(out, &spec::query::check_json(&findings))?;
                    } else {
                        spec::query::print_check(out, g, &areas, &findings)?;
                    }
                    if findings.iter().any(|f| f.severity == spec::query::Severity::Error) {
                        out.flush()?;
                        std::process::exit(1);
                    }
                }
            }
        }
        Cmd::Doc { cmd: DocCmd::Find { query, limit } } => {
            let s = snapshot(&repo, &store, rev, false)?;
            let g = &s.graph;
            let mut text = spec::query::Text::new(&repo, rev);
            let items: Vec<u32> = (0..g.spec.items.len() as u32).filter(|i| g.spec.req(*i).is_none()).collect();
            let q = query.join(" ");
            let hits: Vec<u32> = spec::query::search(&g.spec, &mut text, &items, &q, limit).into_iter().map(|(_, i)| i).collect();
            if cli.json {
                print_json(out, &serde_json::Value::Array(hits.iter().map(|i| spec::query::doc_json(g, &mut text, *i, &q)).collect()))?;
            } else if hits.is_empty() {
                writeln!(out, "no document matches {q:?}")?;
            } else {
                spec::query::print_docs(out, g, &mut text, &hits, &q)?;
            }
        }
        Cmd::Context { query, symbols } => {
            let s = snapshot(&repo, &store, rev, false)?;
            let idx = query::Index::new(&s.graph);
            write!(out, "{}", query::context(&s.graph, &idx, &query.join(" "), symbols))?;
        }
        Cmd::Diff { from, to } => {
            let a = snapshot::for_rev(&repo, &store, &from, false)?;
            let b = snapshot(&repo, &store, to.as_deref(), false)?;
            let d = query::diff(&a.graph, &b.graph);
            if cli.json {
                print_json(out, &d)?;
            } else {
                writeln!(out, "{}  ->  {}", a.label, b.label)?;
                for (key, sign) in [("symbols_added", "+"), ("symbols_removed", "-")] {
                    for v in d[key].as_array().unwrap() {
                        writeln!(out, "{sign} {:<9} {:<40} {}", v["kind"].as_str().unwrap(), v["symbol"].as_str().unwrap(), v["at"].as_str().unwrap())?;
                    }
                }
                for (key, sign) in [("requirements_added", "+"), ("requirements_changed", "~"), ("requirements_removed", "-")] {
                    for v in d[key].as_array().unwrap() {
                        writeln!(out, "{sign} req       {}  {}  {}", v["id"].as_str().unwrap(), v["title"].as_str().unwrap(), v["at"].as_str().unwrap())?;
                    }
                }
                for (key, sign) in [("calls_added", "+"), ("calls_removed", "-")] {
                    for v in d[key].as_array().unwrap() {
                        writeln!(out, "{sign} call  {}  ->  {}", v["from"].as_str().unwrap(), v["to"].as_str().unwrap())?;
                    }
                }
            }
        }
        Cmd::Export => {
            let s = snapshot(&repo, &store, rev, false)?;
            serde_json::to_writer(&mut *out, &query::export(&s.graph))?;
            writeln!(out)?;
        }
        Cmd::Html { symbol, output, open } => {
            let s = snapshot(&repo, &store, rev, false)?;
            let page = html::render(&s.graph, &s.label)?;
            let path = output.unwrap_or_else(|| store.local.join("graph.html"));
            if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&path, page)?;
            let path = path.canonicalize().map(|p| paths::plain(&p)).unwrap_or(path);
            let frag = symbol.map(|sym| format!("#focus={}", sym.replace('%', "%25").replace(' ', "%20").replace('#', "%23"))).unwrap_or_default();
            writeln!(out, "wrote {} ({:.0} KiB)", path.display(), std::fs::metadata(&path)?.len() as f64 / 1024.0)?;
            writeln!(out, "{}{frag}", paths::file_url(&path))?;
            if open {
                html::open(&path);
            }
        }
        Cmd::Hooks { action, force } => git_hooks::run(out, &repo, action == "install", force)?,
        Cmd::Facts { .. } | Cmd::Upgrade { .. } => unreachable!(),
        Cmd::Install { target, force, .. } | Cmd::Uninstall { target, force, .. } => {
            debug_assert!(target == Target::GitHooks);
            git_hooks::run(out, &repo, matches!(cli.cmd, Cmd::Install { .. }), force)?
        }
        Cmd::Clear => {
            store.clear()?;
            writeln!(out, "cleared {}", store.shared.parent().unwrap().display())?;
        }
    }
    Ok(())
}
