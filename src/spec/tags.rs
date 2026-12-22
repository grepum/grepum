//! Coverage tags in code: `[impl->` or `[test->`, a requirement id, `]`.
//!
//! A tag counts when it's in a comment (or a Python docstring), so a string
//! that happens to contain one doesn't. It stands for the definition its
//! comment sits on top of; otherwise for the definition it's written in. A
//! test that is a call (`test("...", () => ...)`) has no definition, so the
//! line of the code is kept too.

use super::id;
use crate::facts::{Coverage, Def, DefKind, Tag};
use crate::lang::Language;
use tree_sitter::{Node, Tree};

const ARROW: &[u8] = b"->req~";

// [impl->req~grepum.req.tags~1]
pub fn collect(support: &dyn Language, src: &[u8], tree: &Tree, defs: &[Def]) -> Vec<Tag> {
    // Almost every file has none: one scan for the arrow settles it.
    if !src.windows(ARROW.len()).any(|w| w == ARROW) {
        return vec![];
    }
    let mut out = vec![];
    let mut offset = 0;
    for (row, line) in src.split(|b| *b == b'\n').enumerate() {
        for (col, kind, req) in in_line(line, row as u32 + 1) {
            let at = offset + col;
            let node = tree.root_node().descendant_for_byte_range(at, at + 1).and_then(comment);
            if let Some(node) = node {
                let (code, def) = target(support, src, node, row as u32 + 1, defs);
                out.push(Tag { kind, req, at: code, def });
            }
        }
        offset += line.len() + 1;
    }
    out
}

/// `[impl->req~...]` and `[test->req~...]` in a line, with their column.
fn in_line(line: &[u8], row: u32) -> Vec<(usize, Coverage, crate::facts::ReqRef)> {
    let mut out = vec![];
    for (open, kind) in [("[impl->", Coverage::Impl), ("[test->", Coverage::Test)] {
        let mut from = 0;
        while let Some(i) = line[from..].windows(open.len()).position(|w| w == open.as_bytes()).map(|i| i + from) {
            let start = i + open.len();
            from = start;
            let Some(len) = line[start..].iter().position(|b| *b == b']') else { break };
            let text = String::from_utf8_lossy(&line[start..start + len]);
            if let Some(r) = id::parse_exact(text.trim(), row) {
                out.push((i, kind, r));
            }
        }
    }
    out.sort_by_key(|t| t.0);
    out
}

/// The comment (or docstring) around a node.
fn comment(n: Node) -> Option<Node> {
    let mut cur = Some(n);
    while let Some(n) = cur {
        if n.kind().contains("comment") || (n.kind() == "string" && n.parent().is_some_and(|p| p.kind() == "expression_statement")) {
            return Some(n);
        }
        cur = n.parent();
    }
    None
}

/// The line of code a tag's comment stands for, and its definition.
fn target(support: &dyn Language, src: &[u8], comment: Node, tag_line: u32, defs: &[Def]) -> (u32, Option<u32>) {
    let line = |n: Node| n.start_position().row as u32 + 1;
    let innermost = |l: u32| {
        defs.iter()
            .enumerate()
            .filter(|(_, d)| d.kind != DefKind::Field && d.line <= l && l <= d.end_line)
            .min_by_key(|(_, d)| d.end_line - d.line)
            .map(|(i, _)| i as u32)
    };
    let row_start = src[..comment.start_byte()].iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    let own_line = src[row_start..comment.start_byte()].iter().all(|b| b.is_ascii_whitespace());
    let is_lead = |n: &Node| n.kind().contains("comment") || n.kind().contains("attribute") || n.kind() == "decorator";
    if own_line && comment.kind() != "string" {
        // Skip the rest of the comment block and attributes; a blank line ends the search.
        let mut end = last_row(src, comment);
        let mut next = comment.next_named_sibling();
        while let Some(n) = next.filter(|n| is_lead(n) && n.start_position().row <= end + 1) {
            end = last_row(src, n);
            next = n.next_named_sibling();
        }
        if let Some(mut n) = next.filter(|n| n.start_position().row <= end + 1) {
            // Python puts a comment that opens a class body before the body's block.
            while n.kind() == "block" {
                match n.named_child(0) {
                    Some(c) => n = c,
                    None => break,
                }
            }
            let (from, to) = (line(n), n.end_position().row as u32 + 1);
            let wrapped = support.wrapper_kinds().contains(&n.kind());
            let def = defs
                .iter()
                .enumerate()
                .filter(|(_, d)| d.kind != DefKind::Field && d.line >= from && d.line <= to)
                .min_by_key(|(_, d)| (d.line, std::cmp::Reverse(d.end_line)))
                .filter(|(_, d)| d.line == from || wrapped)
                .map(|(i, d)| (i as u32, d.line));
            return match def {
                Some((i, l)) => (l, Some(i)),
                None => (from, innermost(from)),
            };
        }
    }
    let def = innermost(tag_line);
    match def.filter(|_| own_line) {
        Some(d) => (defs[d as usize].line, def),
        None => (tag_line, def),
    }
}

/// Rust's line comments include their newline; the row they end on is the one before.
fn last_row(src: &[u8], n: Node) -> usize {
    let end = n.end_position();
    if end.column == 0 && n.end_byte() > n.start_byte() && src[n.end_byte() - 1] == b'\n' { end.row - 1 } else { end.row }
}
