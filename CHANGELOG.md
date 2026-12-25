# Changelog

## 0.2.0

Sonar:

- **Sound absorption is now the Francois-Garrison 1982 formula.** The old one carried that name but was something else, and gave about a sixth of the true value at 50 kHz. If you set a range or a power by it, work it out again.

Constraints and broken sensors:

- **ASSERT fails on "not a number".** It used to pass, because NaN != 0.
- Comparisons, `AND`, `OR`, `NOT`, `VALIDATE` and `TOLERANCE` give NaN when an input is NaN. Before, `NE`, `AND` and `NOT` could turn NaN into "true". `JUMP_IF` on NaN stops the program.
- **Sensor readings now reach the program.** `execute` used to clear them, so `INPUT` read 0. The sonar pipeline failed every batch, and a program whose range includes 0 passed any reading.
- The pipeline checks every reading in a batch, not one.
- The `halt` violation policy now halts. It did nothing before.

Errors that used to pass silently:

- A bad address or jump target, a missing operand, an underflow in `OUTPUT`, and `MOD` by zero are errors.
- `CLAMP` with min above max, or with NaN bounds, no longer stops the run abnormally.
- `LOAD` and `INPUT` obey the stack limit. `CALL` depth is limited by it too.
- The decoder rejects an operand flag other than 0 or 1.
- A PLATO health check with an error status fails.
- Bad numbers and unknown violation policies in the environment are reported. An unknown policy means `halt`.

Also:

- A request's limits can only lower the server's.
- `offline_mode` does not contact the server. A sync interval of 0 no longer ends syncing.
- `INPUT` without an operand reads the next input, and is an error when none is left. `Vm::inputs_read` is new.
- `PlatoCache` implements `Default`.
- Tests for every opcode, tests with random programs, CI, and build outputs are no longer tracked.
