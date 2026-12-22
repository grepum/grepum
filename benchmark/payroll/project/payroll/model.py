"""Input data of the payroll engine."""
from __future__ import annotations

from dataclasses import dataclass
from datetime import date, datetime
from decimal import Decimal


@dataclass(frozen=True)
class Contract:
    employee: str
    hourly_rate: Decimal
    weekly_hours: Decimal


@dataclass(frozen=True)
class Shift:
    start: datetime
    end: datetime
    breaks: tuple[int, ...] = ()  # minutes of each break


@dataclass(frozen=True)
class Training:
    day: date
    minutes: int
    breaks: tuple[int, ...] = ()  # minutes of each break
