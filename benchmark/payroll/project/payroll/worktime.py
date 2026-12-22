"""Working time of shifts."""
from __future__ import annotations

from .model import Shift


# [impl->req~payroll.time.paid-minutes~1]
def paid_minutes(shift: Shift) -> int:
    """Length of the shift minus all breaks."""
    length = int((shift.end - shift.start).total_seconds() // 60)
    return max(0, length - sum(shift.breaks))
