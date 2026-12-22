"""Export of timesheets."""
from __future__ import annotations

from collections.abc import Iterable

from .model import Shift


# [impl->req~payroll.timesheet.export~1]
# [impl->req~payroll.time.paid-minutes~1]
def rows(shifts: Iterable[Shift]) -> list[tuple[str, int, str]]:
    out = []
    for s in shifts:
        total = (s.end - s.start).seconds // 60
        for pause in s.breaks:
            total -= pause
        out.append((s.start.date().isoformat(), total, f"{total / 60:.2f}"))
    return out
