"""Scores a finished agent task (project/TASK.md): one check per rule.

    python3 benchmark/payroll/hidden_tests.py <project dir>

Prints JSON. The agents never see this file. Expected amounts were worked out
by hand from the rules; the comments show how.
"""
from __future__ import annotations

import json
import sys
from datetime import date, datetime
from decimal import Decimal as D

sys.dont_write_bytecode = True
sys.path.insert(0, sys.argv[1])


def at(day: int, hour: int, minute: int = 0, month: int = 3) -> datetime:
    return datetime(2026, month, day, hour, minute)


def pay(start, end, breaks=(), rate="20.00", weekly="40", holidays=()):
    from payroll.model import Contract, Shift
    from payroll.shift_pay import shift_pay
    r = shift_pay(Contract("x", D(rate), D(weekly)), Shift(start, end, tuple(breaks)), set(holidays))
    return tuple(str(D(x).quantize(D("0.0001")).normalize() + D("0.00")) for x in (r.base, r.overtime, r.supplements, r.total))


def is_(got, *want):
    return got == tuple(str(D(w).normalize() + D("0.00")) for w in want)


CHECKS = {
    # 8 h x 20
    "base pay": lambda: is_(pay(at(2, 8), at(2, 16)), "160", "0", "0", "160"),
    # 15 min paid, 30 min not: 7.5 h
    "short breaks are paid": lambda: is_(pay(at(2, 8), at(2, 16), (30, 15)), "150", "0", "0", "150"),
    # 10 h: 2 h x 20 x 25%
    "overtime until June": lambda: is_(pay(at(2, 8), at(2, 18)), "200", "10", "0", "210"),
    # 2 h x 20 x 30%
    "overtime from July": lambda: is_(pay(at(1, 8, month=7), at(1, 18, month=7)), "200", "12", "0", "212"),
    # 11 h part-time: only 1 h beyond 10
    "part-time threshold": lambda: is_(pay(at(2, 8), at(2, 19), weekly="30"), "220", "5", "0", "225"),
    # 34.5 h is part-time, 35 is not
    "part-time limit is 35 h": lambda: is_(pay(at(2, 8), at(2, 18), weekly="35"), "200", "10", "0", "210") and is_(pay(at(2, 8), at(2, 18), weekly="34.5"), "200", "0", "0", "200"),
    # 18-02: 4 h night x 20 x 20%
    "night supplement": lambda: is_(pay(at(2, 18), at(3, 2)), "160", "0", "16", "176"),
    # 04-12: 2 h night
    "night before 06:00": lambda: is_(pay(at(2, 4), at(2, 12)), "160", "0", "8", "168"),
    # 18-02, 60 min break off the day minutes: 7 h base, 4 h night
    "breaks come off day minutes first": lambda: is_(pay(at(2, 18), at(3, 2), (60,)), "140", "0", "16", "156"),
    # 21:30-05:30, 60 min break: 30 day minutes, so 30 off the 450 night minutes = 7 h
    "breaks reach night minutes": lambda: is_(pay(at(2, 21, 30), at(3, 5, 30), (60,)), "140", "0", "28", "168"),
    # 15-22:59: 59 night minutes; 479/60 x 20 = 159.67
    "under 60 night minutes": lambda: is_(pay(at(2, 15), at(2, 22, 59)), "159.67", "0", "0", "159.67"),
    # exactly 60 count
    "60 night minutes": lambda: is_(pay(at(2, 15), at(2, 23)), "160", "0", "4", "164"),
    # 2 h holiday = 40
    "holiday supplement": lambda: is_(pay(at(2, 8), at(2, 10), holidays=[date(2026, 3, 2)]), "40", "0", "40", "80"),
    # 21-23 on a holiday: 100% only, night (1 h) not on top; rate 15: 30
    "supplements don't stack": lambda: is_(pay(at(2, 21), at(2, 23), rate="15.00", holidays=[date(2026, 3, 2)]), "30", "0", "30", "60"),
    # capped at 40, overtime isn't: 10 h
    "cap until June, overtime outside": lambda: is_(pay(at(2, 8), at(2, 18), holidays=[date(2026, 3, 2)]), "200", "10", "40", "250"),
    "cap from July": lambda: is_(pay(at(1, 8, month=7), at(1, 16, month=7), holidays=[date(2026, 7, 1)]), "160", "0", "55", "215"),
    # starts 30 June: old premium and old cap; 20-06 = 10 h, 8 h night = 32 -> 32, overtime 25%
    "shift belongs to its start day": lambda: is_(pay(at(30, 20, month=6), at(1, 6, month=7), holidays=[date(2026, 7, 1)]), "200", "10", "32", "242"),
    # 12.00 -> 14.00, also for the premium: 9 h = 126 + 1 h x 3.50
    "minimum wage until June": lambda: is_(pay(at(2, 8), at(2, 17), rate="12.00"), "126", "3.50", "0", "129.50"),
    # 14.20 -> 14.60
    "minimum wage from July": lambda: is_(pay(at(1, 8, month=7), at(1, 16, month=7), rate="14.20"), "116.80", "0", "0", "116.80"),
    # 18:00-02:03, rate 17.35: 483 min base 139.6675 -> 139.67; 3 min x 25% 0.216875 -> 0.22; 243 night min 14.0535 -> 14.05; total 153.94 (unrounded sum 153.93788)
    "rounding per line": lambda: is_(pay(at(2, 18), at(3, 2, 3), rate="17.35"), "139.67", "0.22", "14.05", "153.94"),
    # 14.30 x 15 min = 3.575 -> 3.58 (half up)
    "rounding half up": lambda: is_(pay(at(2, 8), at(2, 8, 15), rate="14.30"), "3.58", "0", "0", "3.58"),
}


def paid(breaks):
    from payroll.model import Shift
    from payroll.worktime import paid_minutes
    return paid_minutes(Shift(at(2, 8), at(2, 16), breaks))


def sheet(breaks):
    from payroll.model import Shift
    from payroll.timesheet import rows
    return rows([Shift(at(2, 8), at(2, 16), breaks)])


def training(breaks):
    from payroll.leave import training_credit
    from payroll.model import Training
    return training_credit(Training(date(2026, 3, 2), 480, breaks))


CHECKS |= {
    "change: worktime": lambda: paid((30, 10)) == 450 and paid((15, 16)) == 464,
    "change: timesheet": lambda: sheet((30, 10)) == [("2026-03-02", 450, "7.50")],
    "change: training": lambda: training((30, 10)) == 450 and training((15,)) == 480,
}

if __name__ == "__main__":
    result = {}
    for name, check in CHECKS.items():
        try:
            result[name] = bool(check())
        except Exception as e:  # noqa: BLE001 - whatever the agent's code raises is a failed check
            result[name] = f"{type(e).__name__}: {e}"
    ok = sum(v is True for v in result.values())
    print(json.dumps({"passed": ok, "of": len(result), "failed": {k: v for k, v in result.items() if v is not True}}, indent=1))
