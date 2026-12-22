# Agent task: with and without `grepum req`

Run on 2026-12-22 with Claude Sonnet 5.5 (`claude-sonnet-5-5`) as subagents.

**Task** ([TASK.md](../payroll/project/TASK.md)): in an invented payroll project
with 1,200 rules in 111 files, build a function that is governed by 15 of them
(some valid only for part of the year, some overriding others), and bring three functions
in line with a rule whose revision was raised. No rule is named in the task
except the changed one. The result is scored by 24 hidden checks
([hidden_tests.py](../payroll/hidden_tests.py)), one per rule or trap.

**Conditions**: same model, same project, same prompt except for the tools. "Plain" has grep,
file reads and Python. "grepum" has the same plus `grepum` and its
`grepum-requirements` skill. Tokens, tool calls and time are as reported by the agent runtime.

| run | hidden checks | broken links left | tokens | tool calls | time |
|---|---:|---:|---:|---:|---:|
| plain 1 | 24/24 | 0 | 76,634 | 8 | 72 s |
| plain 2 | 24/24 | 0 | 71,999 | 10 | 77 s |
| plain 3 | 24/24 | 0 | 70,576 | 11 | 84 s |
| **plain, mean** | **24/24** | **0** | **73,070** | **9.7** | **78 s** |
| grepum, round 1, 1 | 24/24 | 0 | 84,013 | 7 | 72 s |
| grepum, round 1, 2 | 24/24 | 0 | 84,517 | 9 | 76 s |
| grepum, round 1, 3 | 24/24 | 0 | 86,309 | 9 | 83 s |
| **grepum, round 1, mean** | **24/24** | **0** | **84,946** | **8.3** | **77 s** |
| grepum, round 2, 1 | 24/24 | 0 | 73,849 | 9 | 74 s |
| grepum, round 2, 2 | 24/24 | 0 | 70,288 | 8 | 68 s |
| grepum, round 2, 3 | 24/24 | 0 | 75,405 | 8 | 74 s |
| **grepum, round 2, mean** | **24/24** | **0** | **73,181** | **8.3** | **72 s** |

## What it shows

**No benefit on this task.** Every run found every rule. The first version of
`grepum req` cost 16% more tokens; the released one costs the same as plain tools.

Between the rounds we read the transcripts and changed grepum: all three agents
had started with `req list`, which printed 150 lines of irrelevant rules, and
none used `req find`. `req list` now sums up large sets by area and prints full
sentences for a chosen area, `--not` leaves rules out, and the skill describes
that path. The round 2 improvement is therefore measured on the task it was
tuned on. The plain runs were not repeated.

**Why plain tools did so well**

- The project is tidy: `night.md` holds the night rules, and general rules differ
  from special ones by their id. All three plain runs isolated the 17 general rules with
  one regular expression over the ids.
- Those ids, tags and one-rule-one-sentence sections are the format itself. Both
  sides had them, so this compares the *tool*, not writing requirements this way.
- One session, one rule change. Nothing tests forgetting between sessions,
  hundreds of tagged functions, or years of changes.
- All scores hit the ceiling, so the task can't show a difference in quality.
  Three runs per condition would only show a large one anyway.

## What the agents said

Shortened quotes from their reflections.

Plain:
- "Listing every id without a group or region prefix gave a short list of the general rules. [...] The one real risk is a general rule I missed in a file I only grepped."
- "A reverse index from an id to the files that depend on it, and a note saying which rules apply to everyone, would have helped most."
- "A machine-readable 'applies to' field [...] would have helped."

grepum, round 1:
- "Roughly 1,100 requirements for other groups and regions made `req list` and `req check` mostly noise."
- "The `show` output was the most useful part. It gave the dependency links, the STALE markers for the paid-minutes tags, and the `needed-by` list."
- "`grepum req list` is flat and dominated by hundreds of group and region rules that don't apply here. Reading the [...] general requirement files [...] was faster."

grepum, round 2:
- "`grepum req list` showed the 22 areas at once [...]. Listing the general areas in full gave the rule sentences directly. `grepum show` on paid-minutes~2 listed the STALE tags, so the rework was easy to find."
- "A text search for 'overtime' or 'night' alone would likely have missed them, since they live in files named `wages.md` and `supplements.md`."
- "I can't rule out a general rule hidden inside a group-named area, because `req find` shows 1,076 weaker matches I didn't inspect."

## Repeat it

```
python3 benchmark/payroll/make.py /tmp/payroll --rules 1200   # one copy per run
# let an agent do TASK.md in it, then:
python3 benchmark/payroll/hidden_tests.py /tmp/payroll
```
