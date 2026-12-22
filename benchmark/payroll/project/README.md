# Norland payroll

Python 3, standard library only. Tests: `python3 -m unittest discover -s tests`.

- `requirements/`: the rules, one per heading, each with an id. They are binding.
- `payroll/`: the engine.
- `tests/`: unit tests.

Code and tests name the rule they carry out in a comment above the function:
`[impl->req~<name>~<revision>]` or `[test->req~<name>~<revision>]`. When a
rule's meaning changes, its revision is raised; code tagged with the old
revision has not been adapted yet.
