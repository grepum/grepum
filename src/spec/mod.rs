//! Requirements and documentation, linked to the code graph.
//!
//! Markdown files go through the same pipeline as code: facts per blob
//! (`markdown::extract`), linked per tree. The result is kept apart from the
//! code graph, in [`Spec`], so requirements can't show up in, or change the
//! ranking of, a code query. The two meet in [`Trace`]s: a `[impl->req~...]`
//! tag, a `Depends:` field, an id in prose, a link between documents.
//!
//! - `id`: the `req~name~rev` syntax
//! - `markdown`: sections and requirements of a file
//! - `json`: requirements kept as data, by the mapping in `grepum.json`
//! - `tags`: coverage tags in code comments
//! - `query`: search, coverage check, impact, and how they print

pub mod id;
pub mod json;
pub mod markdown;
pub mod query;
pub mod tags;

use crate::facts::*;
use crate::graph::{GFile, Input};
use crate::lang::{dir_of, normalize_path};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SpecFile {
    pub path: String,
    pub oid: String,
}

/// A section of a Markdown file, or a rule in a JSON file; a requirement when `section.req` is set.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Item {
    pub file: u32,
    pub section: Section,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TraceKind {
    Impl,
    Test,
    Depends,
    /// An id in the prose of a document or another requirement.
    Mention,
    /// A Markdown link to the section.
    Link,
}

impl TraceKind {
    pub fn label(self) -> &'static str {
        match self {
            TraceKind::Impl => "impl",
            TraceKind::Test => "test",
            TraceKind::Depends => "needed-by",
            TraceKind::Mention => "mention",
            TraceKind::Link => "link",
        }
    }
}

impl From<Coverage> for TraceKind {
    fn from(c: Coverage) -> Self {
        match c {
            Coverage::Impl => TraceKind::Impl,
            Coverage::Test => TraceKind::Test,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// `Graph::files` index, and the definition (`Graph::defs`) if any.
    Code { file: u32, def: Option<u32> },
    /// `Spec::items` index.
    Item(u32),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Trace {
    pub kind: TraceKind,
    pub from: Origin,
    /// Where the reference is written.
    pub line: u32,
    /// For tags, the line of the code it stands for.
    pub at: u32,
    /// The requirement as written (empty for links).
    pub name: String,
    pub rev: Option<u32>,
    /// `Spec::items` index: the named revision, or the newest one if that
    /// doesn't exist (then `stale`). None: no such requirement.
    pub to: Option<u32>,
    pub stale: bool,
    /// A test that runs once per case (`Tag::many`).
    pub many: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Problem {
    pub file: u32,
    pub line: u32,
    /// The requirement it's about, when known.
    pub req: Option<String>,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Spec {
    pub files: Vec<SpecFile>,
    pub items: Vec<Item>,
    pub traces: Vec<Trace>,
    /// Mistakes in the Markdown or JSON itself.
    pub problems: Vec<Problem>,
}

impl Spec {
    pub fn req(&self, item: u32) -> Option<&Req> {
        self.items[item as usize].section.req.as_ref()
    }

    /// Requirements, as (item, requirement).
    pub fn reqs(&self) -> impl Iterator<Item = (u32, &Req)> {
        self.items.iter().enumerate().filter_map(|(i, it)| Some((i as u32, it.section.req.as_ref()?)))
    }

    /// Requirements named `r.name`: that revision, or all of them.
    pub fn resolve(&self, r: &ReqRef) -> Vec<u32> {
        self.reqs().filter(|(_, q)| q.name == r.name && r.rev.is_none_or(|v| v == q.rev)).map(|(i, _)| i).collect()
    }

    pub fn loc(&self, item: u32) -> String {
        let it = &self.items[item as usize];
        format!("{}:{}", self.files[it.file as usize].path, it.section.line)
    }

    /// The innermost section of a file around a line.
    pub fn at_line(&self, file: u32, line: u32) -> Option<u32> {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, it)| it.file == file && it.section.line <= line && line <= it.section.end_line)
            .max_by_key(|(_, it)| it.section.line)
            .map(|(i, _)| i as u32)
    }

    /// Whether an item comes from a JSON file, where the source doesn't show its sentence.
    pub fn is_data(&self, item: u32) -> bool {
        Lang::from_path(&self.files[self.items[item as usize].file as usize].path) != Some(Lang::Markdown)
    }

    pub fn file(&self, path: &str) -> Option<u32> {
        self.files.iter().position(|f| f.path == path).map(|i| i as u32)
    }
}

/// Link the Markdown `docs` with each other and with the tags in `code`,
/// whose files and definitions are numbered as in `files`.
pub fn link(docs: &[Input], code: &[Input], files: &[GFile]) -> Spec {
    let mut spec = Spec::default();
    for (fi, inp) in docs.iter().enumerate() {
        spec.files.push(SpecFile { path: inp.path.clone(), oid: inp.oid.clone() });
        let Some(doc) = &inp.facts.doc else { continue };
        for s in &doc.sections {
            let mut section = s.clone();
            if section.title.is_empty() {
                section.title = inp.path.rsplit('/').next().unwrap_or_default().to_string();
            }
            spec.items.push(Item { file: fi as u32, section });
        }
        for (line, req, message) in &doc.problems {
            spec.problems.push(Problem { file: fi as u32, line: *line, req: req.clone(), message: message.clone() });
        }
    }

    let mut by_name: HashMap<&str, Vec<(u32, u32)>> = HashMap::new(); // name -> (revision, item)
    for (i, r) in spec.items.iter().enumerate().filter_map(|(i, it)| Some((i, it.section.req.as_ref()?))) {
        by_name.entry(&r.name).or_default().push((r.rev, i as u32));
    }
    let trace = |kind: TraceKind, from: Origin, r: &ReqRef, at: u32| {
        let revs = by_name.get(r.name.as_str());
        let exact = revs.and_then(|v| v.iter().find(|(rev, _)| Some(*rev) == r.rev));
        let to = exact.or_else(|| revs.and_then(|v| v.iter().max_by_key(|(rev, _)| *rev)));
        Trace { kind, from, line: r.line, at, name: r.name.clone(), rev: r.rev, to: to.map(|(_, i)| *i), stale: exact.is_none() && to.is_some(), many: false }
    };

    let mut traces = vec![];
    for (fi, inp) in code.iter().enumerate() {
        for t in &inp.facts.tags {
            let from = Origin::Code { file: fi as u32, def: t.def.map(|d| files[fi].first_def + d) };
            traces.push(Trace { many: t.many, ..trace(t.kind.into(), from, &t.req, t.at) });
        }
    }
    let mut first = 0u32;
    for (fi, inp) in docs.iter().enumerate() {
        let Some(doc) = &inp.facts.doc else { continue };
        for (i, s) in doc.sections.iter().enumerate() {
            for d in s.req.iter().flat_map(|r| &r.depends) {
                traces.push(trace(TraceKind::Depends, Origin::Item(first + i as u32), d, d.line));
            }
        }
        for (s, r) in &doc.mentions {
            traces.push(trace(TraceKind::Mention, Origin::Item(first + s), r, r.line));
        }
        for (s, target, line) in &doc.links {
            let (path, anchor) = target.split_once('#').unwrap_or((target, ""));
            let path = normalize_path(&format!("{}/{path}", dir_of(&inp.path)));
            let to = spec.files.iter().position(|f| f.path == path).and_then(|f| {
                let mut of_file = spec.items.iter().enumerate().filter(|(_, it)| it.file == f as u32);
                let mut same = of_file.clone().filter(|(_, it)| it.section.slug == anchor);
                same.next().or_else(|| of_file.next()).map(|(i, _)| i as u32)
            });
            // Links to anything but a Markdown file aren't ours to follow.
            if to.is_some() && to != Some(first + s) {
                debug_assert!(fi < spec.files.len());
                let from = Origin::Item(first + s);
                traces.push(Trace { kind: TraceKind::Link, from, line: *line, at: *line, name: String::new(), rev: None, to, stale: false, many: false });
            }
        }
        first += doc.sections.len() as u32;
    }
    drop(by_name);
    spec.traces = traces;
    spec
}
