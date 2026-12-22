# Task

Two things are needed. The rules in `requirements/` decide how; where this
text and a rule differ, the rule wins.

1. **Pay of a shift.** Add `payroll/shift_pay.py` with

       shift_pay(contract: Contract, shift: Shift, holidays: set[date]) -> ShiftPay

   for employees under the general agreement (not one of the special groups such
   as apprentices or drivers). `Contract` and `Shift` are in `payroll/model.py`.
   `ShiftPay` is a dataclass you add with the `Decimal` fields `base`,
   `overtime`, `supplements` and `total`. `holidays` holds the public holidays.
   Find every rule that affects the result, including the general ones.

2. **Paid minutes changed.** `req~payroll.time.paid-minutes` was raised to
   revision 2, but the code still follows revision 1. Bring everything that
   counts paid minutes in line with it, with its tests.

Write tests for what you add and tag code and tests as the README describes.
