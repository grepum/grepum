//! Questions about requirements and documents, and how the answers print.
//!
//! Output is made for agents: every line that names a place has `path:line`,
//! so it pipes into `grepum show -`; every search hit carries the rule's full
//! sentence and what covers it, so most questions take one call.

use super::{Origin, Spec, Trace, TraceKind};
use crate::extract::normalize;
use crate::facts::*;
use crate::git::Repo;
use crate::graph::Graph;
use crate::lang::{dir_of, normalize_path};
use crate::query::{self, words};
use crate::refs::{self, Use};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{self, Write};

/// Longest statement or snippet printed in a list.
const MAX_TEXT_CHARS: usize = 320;
/// Longest source line printed for a link.
const MAX_CODE_CHARS: usize = 110;
/// Users of a function that `req impact` prints before the rest is only counted.
const MAX_USERS: usize = 8;
/// Requirements named for one of those users.
const MAX_ALONGSIDE: usize = 5;

/// File contents, from the worktree or the blobs of `--rev`.
pub struct Text<'r> {
    repo: &'r Repo,
    from_git: bool,
    cache: HashMap<String, Vec<String>>, // by path
}

impl<'r> Text<'r> {
    pub fn new(repo: &'r Repo, rev: Option<&str>) -> Self {
        Text { repo, from_git: rev.is_some(), cache: HashMap::new() }
    }

    /// Read many files at once: one git process instead of one per file.
    fn load<'a>(&mut self, files: impl Iterator<Item = (&'a str, &'a str)>) {
        let wanted: Vec<(&str, &str)> = files.filter(|(p, _)| !self.cache.contains_key(*p)).collect();
        if wanted.is_empty() {
            return;
        }
        let mut blobs = HashMap::new();
        if self.from_git {
            let oids: Vec<String> = wanted.iter().map(|(_, o)| o.to_string()).collect();
            blobs = self.repo.read_blobs(&oids).unwrap_or_default();
        }
        for (path, oid) in wanted {
            let raw = if self.from_git { blobs.get(oid).cloned() } else { std::fs::read(self.repo.toplevel.join(path)).ok() };
            let lines = String::from_utf8_lossy(&normalize(&raw.unwrap_or_default())).lines().map(str::to_string).collect();
            self.cache.insert(path.to_string(), lines);
        }
    }

    fn lines(&mut self, path: &str, oid: &str, from: u32, to: u32) -> &[String] {
        self.load(std::iter::once((path, oid)));
        let all = &self.cache[path];
        let to = (to as usize).min(all.len());
        &all[(from.max(1) as usize - 1).min(to)..to]
    }

    fn line(&mut self, path: &str, oid: &str, line: u32) -> String {
        clip(self.lines(path, oid, line, line).first().map(|l| l.trim()).unwrap_or(""), MAX_CODE_CHARS)
    }

    fn section(&mut self, spec: &Spec, item: u32, to: u32) -> Vec<String> {
        let it = &spec.items[item as usize];
        let f = &spec.files[it.file as usize];
        self.lines(&f.path, &f.oid, it.section.line, to).to_vec()
    }
}

fn clip(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

// ------------------------------------------------------------------ search

/// How well a word of the text answers a word of the query: the same word, or
/// a form of it (`deduct` / `deductions`, `calculate` / `calculating`).
fn similarity(query: &str, word: &str) -> f64 {
    if query == word {
        return 1.0;
    }
    let common = query.bytes().zip(word.bytes()).take_while(|(a, b)| a == b).count();
    let (short, long) = (query.len().min(word.len()), query.len().max(word.len()));
    let form = (common == short && short >= 4) || (common >= 5 && common * 10 >= long * 7) || stem(query) == stem(word);
    if form { 0.7 } else { 0.0 }
}

/// A word without its common English ending.
fn stem(w: &str) -> &str {
    let cut = ["ing", "ed", "es", "s", "e"].iter().find_map(|e| w.strip_suffix(e).filter(|s| s.len() >= 3));
    cut.unwrap_or(w)
}

/// Items ranked by how rare and how frequent the query's words are in them
/// (BM25); words in the title, id or enclosing headings count more.
pub fn search(spec: &Spec, text: &mut Text, items: &[u32], query: &str, limit: usize) -> Vec<(f64, u32)> {
    let mut wanted: Vec<String> = words(query);
    wanted.sort();
    wanted.dedup();
    if wanted.is_empty() || items.is_empty() {
        return vec![];
    }
    let used: HashSet<u32> = items.iter().map(|i| spec.items[*i as usize].file).collect();
    text.load(used.iter().map(|f| (spec.files[*f as usize].path.as_str(), spec.files[*f as usize].oid.as_str())));

    // Per item: how strongly each query word occurs, and its length.
    let mut tf: Vec<Vec<f64>> = Vec::with_capacity(items.len());
    let mut len: Vec<f64> = Vec::with_capacity(items.len());
    let mut titles: Vec<f64> = Vec::with_capacity(items.len());
    for i in items {
        let s = &spec.items[*i as usize].section;
        let mut hits = vec![0.0; wanted.len()];
        let mut n = 0;
        let mut add = |t: &str, weight: f64| {
            for w in words(t) {
                n += 1;
                for (q, h) in wanted.iter().zip(&mut hits) {
                    *h += weight * similarity(q, &w);
                }
            }
        };
        add(&s.title, 3.0);
        s.req.iter().for_each(|r| add(&r.name, 3.0));
        s.parents.iter().for_each(|p| add(p, 1.0));
        // The first line of a section is its title; a rule in JSON has no such line.
        let data = spec.is_data(*i);
        s.req.iter().filter(|_| data).for_each(|r| add(&r.statement, 1.0));
        text.section(spec, *i, s.own_end).iter().skip(usize::from(!data)).for_each(|l| add(l, 1.0));
        // How much of the title the query names: "night supplement" means the rule
        // of that name before "Night supplement of interns".
        let title = words(&s.title);
        let named = title.iter().filter(|t| wanted.iter().any(|q| similarity(q, t) > 0.0)).count();
        titles.push(named as f64 / title.len().max(1) as f64);
        tf.push(hits);
        len.push(n as f64);
    }
    let n = items.len() as f64;
    let avg = (len.iter().sum::<f64>() / n).max(1.0);
    let idf: Vec<f64> = (0..wanted.len())
        .map(|q| {
            let df = tf.iter().filter(|h| h[q] > 0.0).count() as f64;
            (1.0 + (n - df + 0.5) / (df + 0.5)).ln()
        })
        .collect();
    let mut out: Vec<(f64, u32)> = items
        .iter()
        .enumerate()
        .filter_map(|(k, i)| {
            let score: f64 = tf[k].iter().zip(&idf).map(|(f, w)| w * f * 2.2 / (f + 1.2 * (0.25 + 0.75 * len[k] / avg))).sum();
            (score > 0.0).then_some((score * (1.0 + 0.5 * titles[k]), *i))
        })
        .collect();
    out.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    out.truncate(limit);
    out
}

/// Whether a requirement applies on a day.
pub fn applies(r: &Req, on: &str) -> bool {
    r.valid.0.as_deref().is_none_or(|a| a <= on) && r.valid.1.as_deref().is_none_or(|b| on <= b)
}

/// `payroll.overtime` covers `payroll.overtime` and `payroll.overtime.premium`.
pub fn in_area(name: &str, areas: &[String]) -> bool {
    areas.is_empty()
        || areas.iter().any(|a| {
            let a = a.trim_start_matches(super::id::PREFIX).split('~').next().unwrap_or("").trim_end_matches(['.', '*']);
            name == a || name.strip_prefix(a).is_some_and(|r| r.starts_with('.'))
        })
}

/// Requirements in `areas` (all when empty), in force `on` a day, without
/// those that have a form of a word in `not` in their name or title.
pub fn select(spec: &Spec, areas: &[String], on: Option<&str>, not: &[String]) -> Vec<u32> {
    let not: Vec<String> = not.iter().flat_map(|n| words(n)).collect();
    spec.reqs()
        .filter(|(_, r)| in_area(&r.name, areas) && on.is_none_or(|d| applies(r, d)))
        .filter(|(i, r)| {
            let named = || words(&r.name).into_iter().chain(words(&spec.items[*i as usize].section.title));
            not.is_empty() || !named().any(|w| not.iter().any(|n| similarity(n, &w) > 0.0))
        })
        .map(|(i, _)| i)
        .collect()
}

// ------------------------------------------------------------------- links

fn traces_to(spec: &Spec, item: u32) -> Vec<&Trace> {
    let mut v: Vec<&Trace> = spec.traces.iter().filter(|t| t.to == Some(item)).collect();
    v.sort_by_key(|t| t.kind);
    v
}

fn valid_label(r: &Req) -> Option<String> {
    let (a, b) = (r.valid.0.as_deref(), r.valid.1.as_deref());
    (a.is_some() || b.is_some()).then(|| format!("valid {}..{}", a.unwrap_or(""), b.unwrap_or("")))
}

/// `impl 1, test 0`, with what's missing spelled out.
fn coverage_label(spec: &Spec, item: u32, r: &Req) -> String {
    let count = |k: Coverage| spec.traces.iter().filter(|t| t.to == Some(item) && !t.stale && t.kind == k.into()).count();
    let mut parts = vec![];
    if r.draft {
        parts.push("draft".to_string());
    }
    for k in [Coverage::Impl, Coverage::Test] {
        let n = count(k);
        if n > 0 || r.needs.contains(&k) {
            parts.push(if n == 0 { format!("no {}", k.label()) } else { format!("{} {n}", k.label()) });
        }
    }
    parts.join(", ")
}

/// `reviewed 2026-12-01 by Jane Doe`, or that the review is of an older revision.
fn review_label(r: &Req) -> Option<String> {
    let (v, current) = r.review()?;
    Some(format!("reviewed {} by {}{}", v.date, v.by, if current { String::new() } else { format!(" (STALE: ~{})", v.rev) }))
}

/// Whether someone confirmed this revision.
pub fn is_reviewed(r: &Req) -> bool {
    r.review().is_some_and(|(_, current)| current)
}

fn head(spec: &Spec, item: u32) -> String {
    let s = &spec.items[item as usize].section;
    match &s.req {
        Some(r) => format!("{}  {}  {}", r.id(), s.title, spec.loc(item)),
        None => format!("doc {}  {}", breadcrumb(s), spec.loc(item)),
    }
}

fn breadcrumb(s: &Section) -> String {
    s.parents.iter().chain([&s.title]).map(String::as_str).collect::<Vec<_>>().join(" > ")
}

/// Name, `path:line` and source line of where a trace comes from.
fn origin(g: &Graph, text: &mut Text, t: &Trace) -> (String, String, String) {
    match t.from {
        Origin::Code { file, def } => {
            let f = &g.files[file as usize];
            let name = def.map(|d| g.defs[d as usize].qual.clone()).unwrap_or_default();
            (name, format!("{}:{}", f.path, t.at), text.line(&f.path, &f.oid, t.at))
        }
        Origin::Item(i) => {
            let s = &g.spec.items[i as usize].section;
            let f = &g.spec.files[g.spec.items[i as usize].file as usize];
            match &s.req {
                Some(r) => (r.id(), g.spec.loc(i), s.title.clone()),
                None => (breadcrumb(s), format!("{}:{}", f.path, t.line), text.line(&f.path, &f.oid, t.line)),
            }
        }
    }
}

fn write_link(out: &mut impl Write, g: &Graph, text: &mut Text, t: &Trace, indent: &str) -> io::Result<()> {
    let (name, at, code) = origin(g, text, t);
    let stale = match t.rev {
        _ if !t.stale => String::new(),
        Some(v) => format!("  STALE: written for ~{v}"),
        None => "  (no revision given)".into(),
    };
    let name = if name.is_empty() { String::new() } else { format!("  {name}") };
    let many = if t.many { "  (parameterized)" } else { "" };
    writeln!(out, "{indent}{:<10}{name}  {at}  {code}{many}{stale}", t.kind.label())
}

fn link_json(g: &Graph, text: &mut Text, t: &Trace) -> Value {
    let (name, at, code) = origin(g, text, t);
    json!({"kind": t.kind.label(), "from": name, "at": at, "code": code, "stale": t.stale, "parameterized": t.many})
}

/// The requirements a definition is tagged with, one line each, for `show` and `context`.
pub fn tags_of(g: &Graph, def: u32) -> Vec<String> {
    let mut out = vec![];
    for t in &g.spec.traces {
        if !matches!(t.from, Origin::Code { def: Some(d), .. } if d == def) {
            continue;
        }
        let verb = if t.kind == TraceKind::Impl { "implements" } else { "tests" };
        out.push(match t.to {
            Some(i) if !t.stale => format!("{verb} {}", head(&g.spec, i)),
            Some(i) => format!("{verb} req~{}~{}  STALE: now {}", t.name, t.rev.map(|r| r.to_string()).unwrap_or("?".into()), head(&g.spec, i)),
            None => format!("{verb} req~{}  (no such requirement)", t.name),
        });
    }
    out
}

// ------------------------------------------------------------------- print

fn write_req(out: &mut impl Write, g: &Graph, item: u32) -> io::Result<()> {
    let Some(r) = g.spec.req(item) else { return Ok(()) };
    writeln!(out, "{}", head(&g.spec, item))?;
    writeln!(out, "    {}", clip(&r.statement, MAX_TEXT_CHARS))?;
    let mut facts = vec![coverage_label(&g.spec, item, r)];
    facts.extend(valid_label(r));
    facts.extend(review_label(r));
    facts.retain(|f| !f.is_empty());
    if !r.depends.is_empty() {
        facts.push(format!("depends on {}", r.depends.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join(", ")));
    }
    if !facts.is_empty() {
        writeln!(out, "    [{}]", facts.join("; "))?;
    }
    Ok(())
}

pub fn print_reqs(out: &mut impl Write, g: &Graph, items: &[u32]) -> io::Result<()> {
    items.iter().try_for_each(|i| write_req(out, g, *i))
}

/// One line per requirement.
pub fn print_list(out: &mut impl Write, g: &Graph, items: &[u32]) -> io::Result<()> {
    for i in items {
        let Some(r) = g.spec.req(*i) else { continue };
        let cov = coverage_label(&g.spec, *i, r);
        let facts: Vec<String> = [Some(cov), valid_label(r), review_label(r)].into_iter().flatten().filter(|f| !f.is_empty()).collect();
        writeln!(out, "{}  [{}]", head(&g.spec, *i), facts.join("; "))?;
    }
    Ok(())
}

/// Longest list printed rule by rule; beyond it, `req list` sums up areas.
pub const MAX_LIST: usize = 40;

/// A large set of requirements by sub-area: the first name part they don't all
/// share, how many there are, and the titles of small groups.
pub fn print_areas(out: &mut impl Write, g: &Graph, items: &[u32]) -> io::Result<()> {
    let names: Vec<Vec<&str>> = items.iter().filter_map(|i| g.spec.req(*i)).map(|r| r.name.split('.').collect()).collect();
    let first = names.first().cloned().unwrap_or_default();
    let shared = (0..first.len()).take_while(|k| names.iter().all(|n| n.get(*k) == Some(&first[*k]) && n.len() > k + 1)).count();
    let mut groups: std::collections::BTreeMap<String, Vec<u32>> = Default::default();
    for (i, n) in items.iter().zip(&names) {
        groups.entry(n[..=shared].join(".")).or_default().push(*i);
    }
    writeln!(out, "{} requirements in {} areas", items.len(), groups.len())?;
    let width = groups.keys().map(|k| k.len()).max().unwrap_or(0).min(48);
    for (area, of) in &groups {
        let titles: Vec<&str> = of.iter().take(3).map(|i| g.spec.items[*i as usize].section.title.as_str()).collect();
        let more = if of.len() > 3 { "; ..." } else { "" };
        writeln!(out, "  {area:<width$}  {:>4}  {}{more}", of.len(), clip(&titles.join("; "), 150))?;
    }
    writeln!(out, "`grepum req list <area>` lists one; `grepum req find <words>` searches all; `--not <word>` leaves out; `--all` prints every rule")
}

pub fn req_json(g: &Graph, item: u32) -> Value {
    let it = &g.spec.items[item as usize];
    let Some(r) = &it.section.req else { return Value::Null };
    let count = |k: TraceKind| g.spec.traces.iter().filter(|t| t.to == Some(item) && !t.stale && t.kind == k).count();
    json!({
        "id": r.id(), "name": r.name, "revision": r.rev, "title": it.section.title, "at": g.spec.loc(item), "statement": r.statement,
        "valid_from": r.valid.0, "valid_to": r.valid.1, "source": r.source, "draft": r.draft, "cases": r.cases,
        "needs": r.needs.iter().map(|n| n.label()).collect::<Vec<_>>(),
        "depends": r.depends.iter().map(|d| match d.rev { Some(v) => format!("req~{}~{v}", d.name), None => format!("req~{}", d.name) }).collect::<Vec<_>>(),
        "impl": count(TraceKind::Impl), "test": count(TraceKind::Test),
        "reviewed": r.review().map(|(v, current)| json!({"revision": v.rev, "date": v.date, "by": v.by, "current": current})),
    })
}

/// Document search hits: where, and the line that matches best.
pub fn print_docs(out: &mut impl Write, g: &Graph, text: &mut Text, items: &[u32], query: &str) -> io::Result<()> {
    for i in items {
        let s = &g.spec.items[*i as usize].section;
        writeln!(out, "{}-{}", head(&g.spec, *i), s.own_end)?;
        if let Some(l) = best_line(g, text, *i, query) {
            writeln!(out, "    {l}")?;
        }
    }
    Ok(())
}

fn best_line(g: &Graph, text: &mut Text, item: u32, query: &str) -> Option<String> {
    let wanted = words(query);
    let skip = usize::from(g.spec.items[item as usize].section.level > 0);
    let lines = text.section(&g.spec, item, g.spec.items[item as usize].section.own_end);
    let score = |l: &str| {
        let ws = words(l);
        wanted.iter().map(|q| ws.iter().map(|w| similarity(q, w)).fold(0.0, f64::max)).sum::<f64>()
    };
    let mut best: Option<(f64, &String)> = None;
    for l in lines.iter().skip(skip).filter(|l| !l.trim().is_empty()) {
        let s = score(l);
        if best.is_none_or(|(b, _)| s > b) {
            best = Some((s, l));
        }
    }
    best.map(|(_, l)| clip(l.trim(), MAX_TEXT_CHARS))
}

pub fn doc_json(g: &Graph, text: &mut Text, item: u32, query: &str) -> Value {
    let s = &g.spec.items[item as usize].section;
    json!({"title": breadcrumb(s), "at": g.spec.loc(item), "end_line": s.own_end, "line": best_line(g, text, item, query)})
}

/// The section as written, then everything linked to it.
pub fn print_show(out: &mut impl Write, g: &Graph, text: &mut Text, item: u32) -> io::Result<()> {
    let s = &g.spec.items[item as usize].section;
    writeln!(out, "{}-{}", head(&g.spec, item), s.end_line)?;
    if let Some(r) = s.req.as_ref().filter(|_| g.spec.is_data(item)) {
        writeln!(out, "  {}\n", r.statement)?;
    }
    for l in text.section(&g.spec, item, s.end_line) {
        writeln!(out, "  {l}")?;
    }
    writeln!(out, "links:")?;
    let mut any = false;
    for t in g.spec.traces.iter().filter(|t| t.kind == TraceKind::Depends && t.from == Origin::Item(item)) {
        any = true;
        match t.to {
            Some(d) => writeln!(out, "  {:<10}  {}{}", "depends-on", head(&g.spec, d), if t.stale { "  STALE: written for an older revision" } else { "" })?,
            None => writeln!(out, "  {:<10}  req~{}  (no such requirement)", "depends-on", t.name)?,
        }
    }
    for t in traces_to(&g.spec, item) {
        any = true;
        write_link(out, g, text, t, "  ")?;
    }
    if !any {
        writeln!(out, "  (none)")?;
    }
    Ok(())
}

pub fn show_json(g: &Graph, text: &mut Text, item: u32) -> Value {
    let s = &g.spec.items[item as usize].section;
    let body = text.section(&g.spec, item, s.end_line).join("\n");
    let links: Vec<Value> = traces_to(&g.spec, item).into_iter().map(|t| link_json(g, text, t)).collect();
    json!({"kind": if s.req.is_some() { "req" } else { "doc" }, "title": breadcrumb(s), "at": g.spec.loc(item), "end_line": s.end_line,
           "requirement": req_json(g, item), "text": body, "links": links})
}

pub fn print_refs(out: &mut impl Write, g: &Graph, text: &mut Text, item: u32) -> io::Result<()> {
    writeln!(out, "{}", head(&g.spec, item))?;
    let links = traces_to(&g.spec, item);
    for t in &links {
        write_link(out, g, text, t, "  ")?;
    }
    if links.is_empty() {
        writeln!(out, "  (nothing refers to it)")?;
    }
    Ok(())
}

pub fn refs_json(g: &Graph, text: &mut Text, item: u32) -> Value {
    let links: Vec<Value> = traces_to(&g.spec, item).into_iter().map(|t| link_json(g, text, t)).collect();
    json!({"requirement": req_json(g, item), "at": g.spec.loc(item), "references": links})
}

/// Table of contents of a Markdown file.
pub fn print_outline(out: &mut impl Write, g: &Graph, file: u32) -> io::Result<()> {
    writeln!(out, "{}", g.spec.files[file as usize].path)?;
    for it in g.spec.items.iter().filter(|it| it.file == file) {
        let s = &it.section;
        let id = s.req.as_ref().map(|r| format!("  {}", r.id())).unwrap_or_default();
        writeln!(out, "  {:>5}-{:<5} {}{}{id}", s.line, s.end_line, "  ".repeat((s.level as usize).saturating_sub(1)), s.title)?;
    }
    Ok(())
}

pub fn outline_json(g: &Graph, file: u32) -> Value {
    let sections = g.spec.items.iter().filter(|it| it.file == file).map(|it| &it.section);
    json!({"file": g.spec.files[file as usize].path, "sections": sections.map(|s| json!({
        "title": s.title, "level": s.level, "line": s.line, "end_line": s.end_line, "requirement": s.req.as_ref().map(Req::id),
    })).collect::<Vec<_>>()})
}

// ------------------------------------------------------------------ impact

/// `start` and every requirement that depends on it, directly or not, with depth.
pub fn dependents(spec: &Spec, start: &[u32]) -> Vec<(u32, u32)> {
    let mut seen: HashSet<u32> = start.iter().copied().collect();
    let mut out: Vec<(u32, u32)> = start.iter().map(|i| (0, *i)).collect();
    let mut k = 0;
    while k < out.len() {
        let (depth, item) = out[k];
        for t in spec.traces.iter().filter(|t| t.kind == TraceKind::Depends && t.to == Some(item)) {
            if let Origin::Item(from) = t.from {
                if seen.insert(from) {
                    out.push((depth + 1, from));
                }
            }
        }
        k += 1;
    }
    out
}

fn covering(spec: &Spec, item: u32) -> impl Iterator<Item = &Trace> {
    let mut v = traces_to(spec, item);
    v.retain(|t| matches!(t.kind, TraceKind::Impl | TraceKind::Test));
    v.into_iter()
}

/// Code that uses a definition a requirement is tagged on.
struct User {
    file: u32,
    line: u32,
    /// None: code outside any definition.
    def: Option<u32>,
    kind: Use,
    /// Other requirements implemented by code this user also uses.
    alongside: Vec<u32>,
}

// [impl->req~grepum.req.impact~2]
/// What uses the code of `item` at `def`, once per user. An object that only
/// collects functions (`const rules = { overtime, cap }`) isn't where they
/// run, so what uses the object is listed too.
fn users(g: &Graph, idx: &query::Index, item: u32, def: u32) -> Vec<User> {
    let mut out: Vec<User> = vec![];
    let mut targets = vec![def];
    let mut k = 0;
    while k < targets.len() {
        for s in refs::sites(g, idx, &targets[k..=k], &[]) {
            // Its own test is listed as such; a user is listed once.
            let tagged = |d: u32| g.spec.traces.iter().any(|t| t.to == Some(item) && matches!(t.from, Origin::Code { def: Some(x), .. } if x == d));
            let known = match s.from {
                Some(d) => d == def || tagged(d) || out.iter().any(|u| u.def == Some(d)),
                None => {
                    let test = |t: &Trace| t.kind == TraceKind::Test && matches!(t.from, Origin::Code { file, .. } if file == s.file);
                    out.iter().any(|u| u.def.is_none() && (u.file, u.line) == (s.file, s.line)) || g.spec.traces.iter().any(|t| t.to == Some(item) && test(t))
                }
            };
            if known {
                continue;
            }
            if let Some(d) = s.from.filter(|d| s.kind == Use::Value && g.defs[*d as usize].kind == DefKind::Object) {
                targets.push(d);
            }
            let mut alongside: Vec<u32> = vec![];
            for e in s.from.iter().flat_map(|d| idx.outgoing.get(d)).flatten().map(|e| &g.edges[*e]) {
                for t in g.spec.traces.iter().filter(|t| t.kind == TraceKind::Impl && matches!(t.from, Origin::Code { def: Some(x), .. } if x == e.to)) {
                    alongside.extend(t.to.filter(|i| *i != item && !alongside.contains(i)));
                }
            }
            out.push(User { file: s.file, line: s.line, def: s.from, kind: s.kind, alongside });
        }
        k += 1;
    }
    // Users that say which rules meet come first.
    out.sort_by_key(|u| (u.alongside.is_empty(), u.def.is_none()));
    out
}

/// The definition an `impl` tag stands on.
fn implementing(t: &Trace) -> Option<u32> {
    match t.from {
        Origin::Code { def, .. } if t.kind == TraceKind::Impl => def,
        _ => None,
    }
}

fn user_name(g: &Graph, u: &User) -> String {
    u.def.map_or("(top level)".into(), |d| g.defs[d as usize].qual.clone())
}

pub fn print_impact(out: &mut impl Write, g: &Graph, text: &mut Text, start: &[u32]) -> io::Result<()> {
    let idx = query::Index::new(g);
    let mut using = HashSet::new();
    let all = dependents(&g.spec, start);
    let mut code = HashSet::new();
    for (depth, item) in &all {
        if *depth == 0 {
            writeln!(out, "{}", head(&g.spec, *item))?;
        } else {
            writeln!(out, "{}<- {}", "  ".repeat(*depth as usize), head(&g.spec, *item))?;
        }
        let indent = "  ".repeat(*depth as usize + 1);
        for t in covering(&g.spec, *item) {
            code.insert(origin(g, text, t).1);
            write_link(out, g, text, t, &indent)?;
            let Some(def) = implementing(t) else { continue };
            let found = users(g, &idx, *item, def);
            using.extend(found.iter().map(|u| (u.file, u.line)));
            for u in found.iter().take(MAX_USERS) {
                let f = &g.files[u.file as usize];
                let line = text.line(&f.path, &f.oid, u.line);
                writeln!(out, "{indent}  used-by  {}  {}:{}  {line}", user_name(g, u), f.path, u.line)?;
                if !u.alongside.is_empty() {
                    let ids: Vec<String> = u.alongside.iter().take(MAX_ALONGSIDE).filter_map(|i| g.spec.req(*i)).map(Req::id).collect();
                    let more = u.alongside.len() - ids.len();
                    let more = if more > 0 { format!(" and {more} more") } else { String::new() };
                    writeln!(out, "{indent}           which also uses {}{more}", ids.join(", "))?;
                }
            }
            if found.len() > MAX_USERS {
                writeln!(out, "{indent}  ... {} more; `grepum refs {}` lists all", found.len() - MAX_USERS, g.defs[def as usize].qual)?;
            }
        }
        if covering(&g.spec, *item).next().is_none() {
            writeln!(out, "{indent}(no code is tagged with it)")?;
        }
    }
    writeln!(out, "{} dependent requirement(s), {} place(s) in code; `<-` depends on the one above it", all.len() - start.len(), code.len())?;
    if !using.is_empty() {
        writeln!(out, "{} more place(s) use that code (`used-by`): inferred from the code graph, not tagged; check whether they rely on the rule", using.len())?;
    }
    Ok(())
}

pub fn impact_json(g: &Graph, text: &mut Text, start: &[u32]) -> Value {
    let idx = query::Index::new(g);
    let used_by = |item: u32, def: u32| -> Vec<Value> {
        let id = |i: &u32| g.spec.req(*i).map(Req::id);
        let one = |u: &User| json!({
            "from": user_name(g, u), "at": format!("{}:{}", g.files[u.file as usize].path, u.line), "kind": u.kind.label(),
            "also_uses": u.alongside.iter().filter_map(id).collect::<Vec<_>>(), "inferred": true,
        });
        users(g, &idx, item, def).iter().map(one).collect()
    };
    Value::Array(
        dependents(&g.spec, start)
            .into_iter()
            .map(|(depth, i)| {
                let code: Vec<Value> = covering(&g.spec, i)
                    .map(|t| {
                        let mut link = link_json(g, text, t);
                        if let Some(def) = implementing(t) {
                            link["used_by"] = Value::Array(used_by(i, def));
                        }
                        link
                    })
                    .collect();
                json!({"depth": depth, "requirement": req_json(g, i), "code": code})
            })
            .collect(),
    )
}

// ------------------------------------------------------------------- check

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Severity {
    Error,
    Warning,
}

/// `Finding::kind` of a requirement without the code or tests it needs.
const UNCOVERED: &str = "uncovered";
/// `Finding::kind` of a requirement nobody confirmed, with `req check --reviewed`.
const UNREVIEWED: &str = "unreviewed";
/// Findings of either kind printed before the rest is only counted.
const MAX_UNCOVERED: usize = 25;

pub struct Finding {
    pub severity: Severity,
    pub kind: &'static str,
    pub at: String,
    pub message: String,
}

// [impl->req~grepum.req.coverage~1]
// [impl->req~grepum.req.stale~1]
// [impl->req~grepum.req.validity~1]
// [impl->req~grepum.req.review~1]
/// Everything wrong with the requirements in `areas` (all when empty) and
/// their links. `exists` says whether a repo path exists; `reviewed` asks for
/// a review of every active requirement's current revision.
pub fn check(g: &Graph, areas: &[String], reviewed: bool, exists: &dyn Fn(&str) -> bool) -> Vec<Finding> {
    let spec = &g.spec;
    let mut out = vec![];
    let mut add = |severity, kind, at: String, message: String| out.push(Finding { severity, kind, at, message });
    use Severity::*;

    for p in &spec.problems {
        if p.req.as_ref().map_or(areas.is_empty(), |r| in_area(r, areas)) {
            add(Error, "format", format!("{}:{}", spec.files[p.file as usize].path, p.line), p.message.clone());
        }
    }

    let reqs: Vec<(u32, &Req)> = spec.reqs().filter(|(_, r)| in_area(&r.name, areas)).collect();
    for (k, (i, r)) in reqs.iter().enumerate() {
        for (j, o) in reqs[..k].iter().filter(|(_, o)| o.name == r.name) {
            let starts_before = |a: &Req, b: &Req| match (&a.valid.0, &b.valid.1) {
                (Some(x), Some(y)) => x <= y,
                _ => true,
            };
            if o.rev == r.rev {
                add(Error, "duplicate", spec.loc(*i), format!("{} is already defined at {}", r.id(), spec.loc(*j)));
            } else if starts_before(o, r) && starts_before(r, o) {
                let (old, new) = if o.rev < r.rev { (o, r) } else { (r, o) };
                add(Error, "overlap", spec.loc(*i), format!(
                    "{} and {} apply on the same day; end one with `Valid:`, or delete ~{} if past periods don't need it",
                    old.id(), new.id(), old.rev
                ));
            }
        }
        let dir = dir_of(&spec.files[spec.items[*i as usize].file as usize].path).to_string();
        for c in &r.cases {
            let path = normalize_path(&format!("{dir}/{}", c.split('#').next().unwrap_or(c)));
            if !exists(&path) {
                add(Error, "missing-file", spec.loc(*i), format!("{}: `Cases: {c}` doesn't exist ({path})", r.id()));
            }
        }
        if r.draft {
            continue;
        }
        match r.review() {
            Some((v, false)) => {
                let msg = format!("{}: {} reviewed ~{} on {}; have ~{} reviewed, then add `Reviewed: ~{}, <day>, <who>`", r.id(), v.by, v.rev, v.date, r.rev, r.rev);
                add(if reviewed { Error } else { Warning }, "stale-review", spec.loc(*i), msg);
            }
            None if reviewed => add(Error, UNREVIEWED, spec.loc(*i), format!("{}  {}", r.id(), spec.items[*i as usize].section.title)),
            _ => {}
        }
        let mut missing = vec![];
        for need in &r.needs {
            // A stale tag is reported by itself, below.
            if !spec.traces.iter().any(|t| t.to == Some(*i) && t.kind == (*need).into()) {
                missing.push(need.label());
            }
        }
        if !missing.is_empty() {
            add(Error, UNCOVERED, spec.loc(*i), format!("{}  {}: no {}", r.id(), spec.items[*i as usize].section.title, missing.join(", no ")));
        }
    }

    for t in spec.traces.iter().filter(|t| t.kind != TraceKind::Link && in_area(&t.name, areas)) {
        let path = match t.from {
            Origin::Code { file, .. } => &g.files[file as usize].path,
            Origin::Item(i) => &spec.files[spec.items[i as usize].file as usize].path,
        };
        let at = format!("{path}:{}", t.line);
        let what = match t.kind {
            TraceKind::Impl => "code",
            TraceKind::Test => "test",
            TraceKind::Depends => "`Depends:`",
            _ => "text",
        };
        // Prose may talk about old revisions and examples; code may not.
        let severity = if t.kind == TraceKind::Mention { Warning } else { Error };
        match (t.to, t.rev) {
            (None, _) => add(severity, "unknown", at, format!("{what} names req~{}, which doesn't exist", t.name)),
            (Some(i), Some(v)) if t.stale && t.kind != TraceKind::Mention => {
                let now = spec.req(i).map(Req::id).unwrap_or_default();
                add(Error, "stale", at, format!("{what} is for ~{v}, but the requirement is now {now} ({}); review it, then update the reference", spec.loc(i)));
            }
            (Some(i), None) if t.kind != TraceKind::Mention => {
                add(Error, "no-revision", at, format!("{what} names req~{} without a revision; write {}", t.name, spec.req(i).map(Req::id).unwrap_or_default()));
            }
            _ => {}
        }
    }
    // What's broken comes before what's merely not done yet.
    out.sort_by_key(|f| (f.severity, [UNCOVERED, UNREVIEWED].iter().position(|k| *k == f.kind)));
    out
}

pub fn print_check(out: &mut impl Write, g: &Graph, areas: &[String], findings: &[Finding]) -> io::Result<()> {
    for (n, f) in findings.iter().enumerate() {
        if [UNCOVERED, UNREVIEWED].contains(&f.kind) {
            // Sorted, so findings of a kind follow each other.
            let before = findings[..n].iter().rev().take_while(|p| p.kind == f.kind).count();
            let last = findings.get(n + 1).is_none_or(|next| next.kind != f.kind);
            if before >= MAX_UNCOVERED {
                if last {
                    writeln!(out, "        ... {} more {}; narrow with `grepum req check <area>` (--json has all)", before + 1 - MAX_UNCOVERED, f.kind)?;
                }
                continue;
            }
        }
        let sev = if f.severity == Severity::Error { "error" } else { "warning" };
        writeln!(out, "{sev:<8}{:<12}  {}  {}", f.kind, f.at, f.message)?;
    }
    if findings.iter().any(|f| f.kind == UNREVIEWED) {
        writeln!(out, "        record a review as a field of the requirement: `- Reviewed: ~1, 2026-12-01, Jane Doe` (revision, day, name or role)")?;
    }
    if findings.iter().any(|f| f.kind == UNCOVERED) {
        writeln!(out, "        cover one with a comment above its code or test: `[impl->req~name~1]`, `[test->req~name~1]`")?;
    }
    let reqs: Vec<(u32, &Req)> = g.spec.reqs().filter(|(_, r)| in_area(&r.name, areas)).collect();
    let covered = |i: u32, k: Coverage| g.spec.traces.iter().any(|t| t.to == Some(i) && !t.stale && t.kind == k.into());
    let full = reqs.iter().filter(|(i, r)| !r.draft && r.needs.iter().all(|k| covered(*i, *k))).count();
    let drafts = reqs.iter().filter(|(_, r)| r.draft).count();
    let reviewed = reqs.iter().filter(|(_, r)| is_reviewed(r)).count();
    let errors = findings.iter().filter(|f| f.severity == Severity::Error).count();
    if reqs.is_empty() {
        writeln!(out, "no requirements{}; `grepum req guide` shows how to write one", if areas.is_empty() { "" } else { " in that area" })?;
        return Ok(());
    }
    writeln!(
        out,
        "{} requirement(s): {full} covered{}{}; {errors} error(s), {} warning(s)",
        reqs.len(),
        if reviewed > 0 { format!(", {reviewed} reviewed") } else { String::new() },
        if drafts > 0 { format!(", {drafts} draft") } else { String::new() },
        findings.len() - errors
    )
}

pub fn check_json(findings: &[Finding]) -> Value {
    let errors = findings.iter().filter(|f| f.severity == Severity::Error).count();
    json!({"ok": errors == 0, "errors": errors, "findings": findings.iter().map(|f| json!({
        "severity": if f.severity == Severity::Error { "error" } else { "warning" }, "kind": f.kind, "at": f.at, "message": f.message,
    })).collect::<Vec<_>>()})
}

// ---------------------------------------------------------------- the rest

/// Requirements added, changed and removed between two graphs (by id and text).
pub fn diff(a: &Graph, b: &Graph) -> (Vec<Value>, Vec<Value>, Vec<Value>) {
    let map = |g: &Graph| -> HashMap<String, (u64, String, String)> {
        g.spec.reqs().map(|(i, r)| (r.id(), (r.body, g.spec.items[i as usize].section.title.clone(), g.spec.loc(i)))).collect()
    };
    let (ma, mb) = (map(a), map(b));
    let entry = |id: &String, v: &(u64, String, String)| json!({"id": id, "title": v.1, "at": v.2});
    let mut added: Vec<Value> = mb.iter().filter(|(k, _)| !ma.contains_key(*k)).map(|(k, v)| entry(k, v)).collect();
    let mut changed: Vec<Value> = mb.iter().filter(|(k, v)| ma.get(*k).is_some_and(|o| o.0 != v.0)).map(|(k, v)| entry(k, v)).collect();
    let mut removed: Vec<Value> = ma.iter().filter(|(k, _)| !mb.contains_key(*k)).map(|(k, v)| entry(k, v)).collect();
    for v in [&mut added, &mut changed, &mut removed] {
        v.sort_by_key(|x| x["id"].as_str().unwrap_or("").to_string());
    }
    (added, changed, removed)
}

/// One line for `summary`, if the repository has requirements.
pub fn summary(spec: &Spec) -> Option<String> {
    let mut n = 0;
    let mut open = 0;
    let mut areas: HashMap<String, usize> = HashMap::new();
    for (i, r) in spec.reqs() {
        n += 1;
        let missing = |k: &Coverage| !spec.traces.iter().any(|t| t.to == Some(i) && !t.stale && t.kind == (*k).into());
        open += usize::from(!r.draft && r.needs.iter().any(missing));
        let area = r.name.rsplit_once('.').map_or(r.name.as_str(), |(a, _)| a);
        *areas.entry(area.to_string()).or_default() += 1;
    }
    if n == 0 {
        return None;
    }
    let mut areas: Vec<(String, usize)> = areas.into_iter().collect();
    areas.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let top: Vec<String> = areas.iter().take(6).map(|(a, c)| format!("{a} ({c})")).collect();
    Some(format!("requirements: {n}, {open} not fully covered; areas: {}", top.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_forms() {
        assert_eq!(similarity("overtime", "overtime"), 1.0);
        for (a, b) in [("deductions", "deduction"), ("deduct", "deductions"), ("calculate", "calculated"), ("rounding", "rounded"), ("tax", "taxes"), ("day", "days")] {
            assert!(similarity(a, b) > 0.0, "{a} {b}");
        }
        for (a, b) in [("payment", "payroll"), ("tax", "taxi-driver"), ("in", "income"), ("rate", "ratio")] {
            assert_eq!(similarity(a, b), 0.0, "{a} {b}");
        }
    }

    #[test]
    fn areas() {
        let a = ["req~pay.overtime~2".to_string()];
        assert!(in_area("pay.overtime", &a) && in_area("pay.overtime.premium", &a) && !in_area("pay.overtimes", &a));
        assert!(in_area("x", &[]));
    }
}
