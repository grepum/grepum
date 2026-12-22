import unittest
from datetime import date, datetime

from payroll.leave import training_credit
from payroll.model import Shift, Training
from payroll.timesheet import rows
from payroll.worktime import paid_minutes

DAY = Shift(datetime(2026, 3, 2, 8, 0), datetime(2026, 3, 2, 16, 0), (30, 10))


class WorktimeTest(unittest.TestCase):
    # [test->req~payroll.time.paid-minutes~1]
    def test_breaks_are_deducted(self):
        self.assertEqual(paid_minutes(DAY), 440)

    # [test->req~payroll.timesheet.export~1]
    # [test->req~payroll.time.paid-minutes~1]
    def test_timesheet(self):
        self.assertEqual(rows([DAY]), [("2026-03-02", 440, "7.33")])

    # [test->req~payroll.leave.training-credit~1]
    # [test->req~payroll.time.paid-minutes~1]
    def test_training(self):
        self.assertEqual(training_credit(Training(date(2026, 3, 2), 480, (30, 10))), 440)


if __name__ == "__main__":
    unittest.main()
