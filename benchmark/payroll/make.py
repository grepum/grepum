#!/usr/bin/env python3
"""A made-up payroll project with requirements, for the requirements benchmarks.

    python3 benchmark/payroll/make.py <dir> [--rules 250]

"Norland" and all its rules are invented, so a model can't know them. The rules
that matter for the agent task (`TASK.md`) are written by hand below and spread
over several files, as laws and agreements are; the rest is generated filler
about other groups of workers and other topics, with the same words.
"""
from __future__ import annotations

import argparse
import itertools
import random
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent

# (file, title, id, sentence, fields)
CORE = [
    ("time.md", "Paid minutes", "payroll.time.paid-minutes~2",
     "The payroll engine SHALL count a shift's paid minutes as its length minus its unpaid breaks, where a break of 15 minutes or less is paid and counts as working time.",
     ["Source: Working Time Act 2026, section 4"]),
    ("time.md", "Day of a shift", "payroll.time.shift-day~1",
     "WHEN a shift crosses midnight, the payroll engine SHALL treat the whole shift as belonging to the day on which it starts, also when choosing which revision of a rule applies.",
     ["Source: Working Time Act 2026, section 2"]),
    ("wages.md", "Statutory minimum wage, first half of 2026", "payroll.wage.minimum~1",
     "IF the contractual hourly rate is below 14.00, THEN the payroll engine SHALL use 14.00 as the hourly rate for everything it calculates from that rate.",
     ["Valid: 2026-01-01..2026-06-30", "Source: Minimum Wage Order 2026"]),
    ("wages.md", "Statutory minimum wage from July 2026", "payroll.wage.minimum~2",
     "IF the contractual hourly rate is below 14.60, THEN the payroll engine SHALL use 14.60 as the hourly rate for everything it calculates from that rate.",
     ["Valid: 2026-07-01..", "Source: Minimum Wage Order 2026, second step"]),
    ("overtime.md", "Daily overtime premium, first half of 2026", "payroll.overtime.daily~1",
     "WHEN the paid minutes of a shift exceed 8 hours, the payroll engine SHALL pay a premium of 25% of the hourly rate on the excess, on top of the base pay.",
     ["Valid: ..2026-06-30", "Source: General Collective Agreement, section 7", "Depends: req~payroll.time.paid-minutes~2"]),
    ("overtime.md", "Daily overtime premium from July 2026", "payroll.overtime.daily~2",
     "WHEN the paid minutes of a shift exceed 8 hours, the payroll engine SHALL pay a premium of 30% of the hourly rate on the excess, on top of the base pay.",
     ["Valid: 2026-07-01..", "Source: General Collective Agreement, amendment 3", "Depends: req~payroll.time.paid-minutes~2"]),
    ("part-time.md", "Overtime of part-time employees", "payroll.part-time.overtime-threshold~1",
     "WHILE an employee's contract is below 35 weekly hours, the payroll engine SHALL pay the daily overtime premium only on paid minutes beyond 10 hours of a shift.",
     ["Source: Part-Time Agreement, section 3"]),
    ("night.md", "Night supplement", "payroll.night.supplement~1",
     "WHEN a shift has paid minutes between 22:00 and 06:00, the payroll engine SHALL pay a supplement of 20% of the hourly rate on those night minutes.",
     ["Source: General Collective Agreement, section 9", "Depends: req~payroll.time.paid-minutes~2"]),
    ("night.md", "Breaks in night shifts", "payroll.night.breaks~1",
     "WHEN a shift has both day and night minutes, the payroll engine SHALL deduct unpaid breaks from the day minutes first and from the night minutes only when no day minutes are left.",
     ["Source: General Collective Agreement, section 9, note 2"]),
    ("night.md", "Short night work", "payroll.night.minimum~1",
     "IF a shift has fewer than 60 night minutes after breaks, THEN the payroll engine SHALL pay no night supplement for it.",
     ["Source: General Collective Agreement, section 9, note 3"]),
    ("holidays.md", "Public holiday supplement", "payroll.holiday.supplement~1",
     "WHEN a shift belongs to a public holiday, the payroll engine SHALL pay a supplement of 100% of the hourly rate on all its paid minutes.",
     ["Source: Public Holidays Act, section 5", "Depends: req~payroll.time.shift-day~1"]),
    ("supplements.md", "Supplements don't stack", "payroll.supplement.stacking~1",
     "WHEN more than one supplement applies to the same minutes, the payroll engine SHALL pay only the highest one; an overtime premium is not a supplement and is always paid.",
     ["Source: General Collective Agreement, section 11"]),
    ("supplements.md", "Supplement cap, first half of 2026", "payroll.supplement.cap~1",
     "The payroll engine SHALL limit the sum of all supplements of a shift to 40.00.",
     ["Valid: ..2026-06-30", "Source: General Collective Agreement, section 12"]),
    ("supplements.md", "Supplement cap from July 2026", "payroll.supplement.cap~2",
     "The payroll engine SHALL limit the sum of all supplements of a shift to 55.00.",
     ["Valid: 2026-07-01..", "Source: General Collective Agreement, amendment 3"]),
    ("money.md", "Rounding", "payroll.money.rounding~1",
     "The payroll engine SHALL round each payslip line once, half up to the cent, and never round intermediate results; totals are sums of rounded lines.",
     ["Source: Payslip Ordinance, section 3"]),
    ("leave.md", "Hours credited for training days", "payroll.leave.training-credit~1",
     "WHEN an employee attends training, the payroll engine SHALL credit the paid minutes of the training like a shift.",
     ["Depends: req~payroll.time.paid-minutes~2"]),
    ("timesheets.md", "Timesheet export", "payroll.timesheet.export~1",
     "The payroll engine SHALL export one row per shift with its day, its paid minutes and its hours with two decimals.",
     ["Depends: req~payroll.time.paid-minutes~2"]),
]

GROUPS = {
    "apprentices": "apprentice", "agency workers": "agency", "seasonal workers": "seasonal", "executives": "executive",
    "cross-border commuters": "commuter", "home workers": "home", "ship crews": "crew", "interns": "intern",
    "civil servants": "civil", "drivers": "driver", "care staff": "care", "musicians": "musician",
}
TOPICS = [  # (file, id part, title, sentence with {g}, {n}, {m})
    ("night", "night-supplement", "Night supplement of {g}", "WHEN {g} work between 23:00 and 05:00, the payroll engine SHALL pay a night supplement of {n}% of their hourly rate."),
    ("overtime", "overtime-premium", "Overtime premium of {g}", "WHEN the weekly hours of {g} exceed {m}, the payroll engine SHALL pay an overtime premium of {n}% on the excess hours."),
    ("holidays", "holiday-supplement", "Public holiday supplement of {g}", "WHEN {g} work on a public holiday, the payroll engine SHALL pay a supplement of {n}% on hours after {m}:00."),
    ("supplements", "supplement-cap", "Supplement cap of {g}", "The payroll engine SHALL limit the monthly supplements of {g} to {m}0.00."),
    ("wages", "minimum-rate", "Minimum rate of {g}", "IF the monthly pay of {g} is below {m}0.00, THEN the payroll engine SHALL raise it to that amount."),
    ("time", "break-rule", "Breaks of {g}", "WHEN the shift of {g} is longer than {n} hours, the payroll engine SHALL treat {m} minutes as an unpaid break even if none was recorded."),
    ("sick-pay", "sick-pay", "Sick pay of {g}", "WHEN {g} are ill, the payroll engine SHALL continue to pay {m}% of their average pay from day {n} of the illness."),
    ("pension", "pension-share", "Pension contribution of {g}", "The payroll engine SHALL deduct {n}% of the pensionable pay of {g} as the employee's pension contribution."),
    ("insurance", "health-insurance", "Health insurance of {g}", "WHILE {g} are publicly insured, the payroll engine SHALL split the health insurance contribution of {n}% equally between employer and employee."),
    ("tax", "wage-tax", "Wage tax of {g}", "WHEN the taxable pay of {g} exceeds {m}00.00 in a month, the payroll engine SHALL withhold {n}% wage tax on the excess."),
    ("travel", "travel-allowance", "Travel allowance of {g}", "WHEN {g} travel more than {n} hours on a workday, the payroll engine SHALL pay a tax-free allowance of {m}.00."),
    ("leave", "leave-pay", "Holiday pay of {g}", "WHEN {g} take annual leave, the payroll engine SHALL pay the average of their last {n} months for each day."),
    ("bonus", "yearly-bonus", "Yearly bonus of {g}", "WHEN {g} are employed on 1 December, the payroll engine SHALL pay a bonus of {m}% of a monthly wage."),
    ("garnishment", "garnishment-limit", "Garnishment of {g}", "WHILE a garnishment order is active for {g}, the payroll engine SHALL leave them at least {m}00.00 of net pay."),
    ("termination", "severance", "Severance of {g}", "WHEN the contract of {g} ends after more than {n} years, the payroll engine SHALL pay severance of {m}% of a monthly wage per year."),
    ("reporting", "report-deadline", "Reporting for {g}", "WHEN {g} are hired, the payroll engine SHALL report them to the insurance office within {n} days."),
    ("payslip", "payslip-note", "Payslip note for {g}", "The payslip of {g} SHALL state the {n} most recent changes to their pay."),
    ("retro", "retro-limit", "Corrections for {g}", "WHEN the pay of {g} is corrected, the payroll engine SHALL recalculate at most {n} past months."),
]


def filler(n: int, seed: int = 7) -> list[dict]:
    """`n` generated rules (repeating topics by region once groups run out)."""
    rng = random.Random(seed)
    out = []
    regions = [("", "")] + [(f" in {r}", r.lower()) for r in ("Eastmark", "Westmark", "Highland", "Lowland", "Isles", "Capital", "Harbour", "Border", "Valley")]
    for (region, rid), (g, gid), (file, part, title, text) in itertools.product(regions, GROUPS.items(), TOPICS):
        if len(out) == n:
            break
        who = g + region
        values = dict(g=who, n=rng.randint(3, 24), m=rng.randint(25, 95))
        name = ".".join(x for x in ("payroll", gid, rid, part) if x)
        prev = [r for r in out if r["gid"] == gid and r["rid"] == rid]
        out.append(dict(file=f"{file}{'-' + rid if rid else ''}.md", title=title.format(**values), id=f"{name}~1", text=text.format(**values), gid=gid, rid=rid,
                        fields=[f"Source: Agreement for {who}, section {rng.randint(2, 40)}"] + ([f"Depends: req~{rng.choice(prev)['id']}"] if prev and rng.random() < 0.5 else [])))
    return out


def section(title: str, rid: str, text: str, fields: list[str]) -> str:
    return f"## {title}\n`req~{rid}`\n\n{text}\n\n" + "".join(f"- {f}\n" for f in fields) + "\n"


def make(dst: Path, rules: int) -> list[dict]:
    files: dict[str, list[str]] = {}
    fill = filler(max(0, rules - len(CORE)))
    for r in fill:
        files.setdefault(r["file"], []).append(section(r["title"], r["id"], r["text"], r["fields"]))
    rng = random.Random(1)
    for file, title, rid, text, fields in CORE:  # somewhere among the others, in order
        have = files.setdefault(file, [])
        have.insert(rng.randint(0, len(have)), section(title, rid, text, fields))
    for name, sections in files.items():
        p = dst / "requirements" / name
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(f"# {name[:-3].replace('-', ' ').capitalize()}\n\n" + "".join(sections))
    for src in sorted((HERE / "project").rglob("*")):
        if src.is_file() and "__pycache__" not in src.parts:
            p = dst / src.relative_to(HERE / "project")
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(src.read_text())
    git = ["git", "-C", str(dst), "-c", "user.name=bench", "-c", "user.email=bench@example.com", "-c", "commit.gpgsign=false"]
    subprocess.run([*git, "init", "-q"], check=True)
    subprocess.run([*git, "add", "-A"], check=True)
    subprocess.run([*git, "commit", "-qm", "Norland payroll"], check=True)
    return fill


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("dir", type=Path)
    ap.add_argument("--rules", type=int, default=250)
    a = ap.parse_args()
    make(a.dir, a.rules)
