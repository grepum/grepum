---
name: grepum-requirements
description: Find, write, link and check requirements (business rules, laws, specs, acceptance criteria) with `grepum req`. Use before implementing or changing behaviour in a repository that has requirement ids like `req~payroll.overtime.premium~2`, when asked what the system must do or which law or rule applies, when a rule changes and everything affected must be updated, and when asked to write down requirements. Also covers `grepum doc find` for plans and decisions in Markdown. For finding code, use the `grepum` skill.
---

# Requirements with grepum

A requirement is one rule in a Markdown file, with an id. Code and tests point
to it with a tag in a comment. `grepum` links them; nothing to index or set up.

## Which command

| You want to know | Command |
|---|---|
| What must the system do? | `grepum req find <words>`: each hit has the full rule sentence and its coverage |
| Which rule applied on a day? | `grepum req find <words> --on 2026-05-31` |
| What areas are there, what rules are in one? | `grepum req list`, then `grepum req list payroll.overtime` |
| Same, without rules for other cases | add `--not apprentices --not drivers` to `find` or `list` |
| Full text, table, source, linked code and tests | `grepum show 'req~payroll.overtime.premium~2'` |
| What does a rule change affect? | `grepum req impact <id>`: dependent rules, their code and tests |
| What is missing, outdated or broken? | `grepum req check [area]`: exit 1 on errors |
| Why was it built so, what is planned? | `grepum doc find <words>`: other Markdown, never binding |
| Where or how is it done in code? | `grepum find <words>` (code only) |

`grepum show <Symbol>` prints which requirements a function implements.
Everything takes `--json` and `--rev <rev>`.

## Implement or change behaviour

1. `grepum req list` shows the areas. `grepum req list <area> <area> ...` for
   every one that could matter prints their rules in full sentences. Include the
   general ones: rounding, limits, minimums, dates, exceptions.
   `grepum req find <words>` for what the area names don't tell.
2. `grepum show <id>` where you need the table, notes, or the code already
   linked to a rule. No need to read whole requirement files. Follow
   `depends-on`; mind `Valid:`: two revisions can both be in force, each for
   its own dates.
3. Write the code. Above each function that carries out a rule, and each test
   that proves it, add a comment with the tag:
   `[impl->req~payroll.overtime.premium~2]` or `[test->req~payroll.overtime.premium~2]`
4. `grepum req check <area>` until your area has no errors.

If the code and a requirement disagree, or two requirements do, say so. Don't
quietly change either one. Never add a tag just to silence `req check`: it
claims the code follows the rule.

## Write or change a requirement

Run `grepum req guide` first: it prints the exact format with an example. In short:

```markdown
## Overtime premium
`req~payroll.overtime.premium~2`

WHEN weekly hours exceed the contractual threshold, the payroll engine SHALL
pay the premium rate on the excess hours.

- Valid: 2026-01-01..
- Source: Collective agreement 2026, section 7
- Depends: req~payroll.time.weekly-hours~1
```

- One rule, one sentence, one id. Search first, so you don't write a rule twice.
- Never invent a rule, rate or legal source. Ask, or mark it `Status: draft`.
- Meaning changed? Raise the revision, then `grepum req check` lists every tag
  and dependency still on the old one. Review each before updating its number.
- Old periods still need the old rule? Keep both revisions with separate `Valid:` ranges.

## Reading the output

- `[impl 1, no test; valid 2026-01-01..]`: one place implements it, no test is tagged.
- `STALE`: the tag was written for another revision, so that code may follow the old rule.
- A tag is a claim, not proof. Only passing tests show that the rule is met.
- Tags are read in Python, TypeScript/JavaScript, Rust, Go and C/C++ comments.
