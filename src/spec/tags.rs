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
                let many = kind == Coverage::Test && many_cases(src, tree, node, code);
                out.push(Tag { kind, req, at: code, def, many });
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

// [impl->req~grepum.req.parameterized~1]
/// Whether the test on line `at` runs once per case: in a loop or a callback
/// of `forEach`/`map`, by `test.each`, by a decorator or attribute, or with
/// subtests in a loop of its own.
fn many_cases(src: &[u8], tree: &Tree, comment: Node, at: u32) -> bool {
    let text = |n: Node| std::str::from_utf8(&src[n.byte_range()]).unwrap_or_default();
    let is_loop = |n: Node| matches!(n.kind(), "for_statement" | "for_in_statement" | "for_expression" | "for_range_loop" | "while_statement" | "while_expression" | "loop_expression");
    let over_cases = |f: &str| [".each", ".forEach", ".map", ".flatMap"].iter().any(|m| f.ends_with(m));

    // The largest node that starts on the line: the whole statement or function.
    let start: usize = src.split_inclusive(|b| *b == b'\n').take(at as usize - 1).map(<[u8]>::len).sum();
    let indent = src[start..].iter().take_while(|b| **b == b' ' || **b == b'\t').count();
    let Some(mut node) = tree.root_node().descendant_for_byte_range(start + indent, start + indent) else { return false };
    while let Some(p) = node.parent().filter(|p| p.start_byte() == node.start_byte() && p.parent().is_some()) {
        node = p;
    }

    // `test.each(cases)('...', fn)`, and `` test.each`table`('...', fn) ``.
    let mut call = node;
    while matches!(call.kind(), "expression_statement" | "call_expression" | "await_expression") {
        if call.kind() == "call_expression" && call.child_by_field_name("function").is_some_and(|f| over_cases(text(f))) {
            return true;
        }
        let Some(c) = call.child_by_field_name("function").or_else(|| call.named_child(0)) else { break };
        call = c;
    }

    // `@pytest.mark.parametrize`, `#[case(..)]`, `TEST_P(..)`: next to the test, on either side of the tag.
    let marks = |n: Node| ["parametrize", "parameterized", "#[case", "#[test_case", "#[values"].iter().any(|m| text(n).contains(m));
    let lead = |n: &Node| n.kind().contains("comment") || n.kind() == "attribute_item" || n.kind() == "decorator";
    let siblings = |n: Node| {
        let before = std::iter::successors(n.prev_named_sibling(), |s| s.prev_named_sibling()).take_while(lead).any(marks);
        before || std::iter::successors(Some(n), |s| s.next_named_sibling()).take_while(lead).any(marks)
    };
    if siblings(node) || siblings(comment) || text(node).starts_with("TEST_P(") {
        return true;
    }

    // `for _, c := range cases { t.Run(...) }`, `with self.subTest(...)`.
    let mut todo = vec![node];
    while let Some(n) = todo.pop() {
        if is_loop(n) && [".Run(", ".subTest("].iter().any(|m| text(n).contains(m)) {
            return true;
        }
        todo.extend(n.named_children(&mut n.walk()));
    }

    let mut cur = node;
    while let Some(p) = cur.parent() {
        if is_loop(p) || (p.kind() == "decorated_definition" && p.named_children(&mut p.walk()).take_while(lead).any(marks)) {
            return true;
        }
        // Only what a callback holds is repeated, not the list of cases beside it.
        let callback = matches!(cur.kind(), "arrow_function" | "function_expression");
        if callback && p.kind() == "arguments" && p.parent().and_then(|c| c.child_by_field_name("function")).is_some_and(|f| over_cases(text(f)) || text(f).contains(".each(") || text(f).contains(".each`")) {
            return true;
        }
        if matches!(p.kind(), "function_declaration" | "function_definition" | "function_item" | "method_definition" | "method_declaration") {
            return false;
        }
        cur = p;
    }
    false
}

/// Rust's line comments include their newline; the row they end on is the one before.
fn last_row(src: &[u8], n: Node) -> usize {
    let end = n.end_position();
    if end.column == 0 && n.end_byte() > n.start_byte() && src[n.end_byte() - 1] == b'\n' { end.row - 1 } else { end.row }
}
