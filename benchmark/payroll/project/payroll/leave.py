"""Leave and training."""
from __future__ import annotations

from .model import Training


# [impl->req~payroll.leave.training-credit~1]
# [impl->req~payroll.time.paid-minutes~1]
def training_credit(training: Training) -> int:
    """Minutes credited for a training day."""
    return training.minutes - sum(training.breaks)
