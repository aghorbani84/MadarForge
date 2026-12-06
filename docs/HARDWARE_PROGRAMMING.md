# Hardware programming

MadarForge programs AVR parts through `avrdude`, via a Rust adapter
(`madarforge-toolchain::program`). The adapter's job is to make every dangerous
operation explicit and impossible to trigger by accident.

## Non-negotiable rules

| Rule | Enforced by |
|---|---|
| Never flash implicitly | `ProgramRequest.confirmed` must be `true` (`--yes`) |
| Never guess the artifact | HEX must exist, be non-empty, and live under `build/` |
| Never write fuses silently | `fuses` requires separate `fuse_consent` (`--yes-fuses`) |
| Never run through a shell | argv vector only; no string concatenation |
| Never hang | bounded timeout and bounded captured output |
| Never hide the target | the full command is printed before execution |

An unconfirmed request is refused **before** `avrdude` is even launched. The
`--hex` path is canonicalised and must start with the project's canonical
`build/` directory, so `--hex ../../etc/passwd` cannot be coaxed into a program
operation. A zero-byte artifact is refused: flashing an empty file is a
bricked board waiting to happen.

## Supported programmers

| `--programmer` | avrdude `-c` | Notes |
|---|---|---|
| `usbasp` | `usbasp` | default; USB, no port needed |
| `usbtiny` | `usbtiny` | USB, no port needed |
| `stk500` | `stk500` | serial |
| `arduino` | `arduino` | Arduino-as-ISP; **requires** `--port` |

Udev rules for common USB programmers ship in
`packaging/udev/60-madarforge-programmers.rules`. They are installed by the
package but **not activated automatically** — enabling device permissions is
your decision, not the installer's.

## Fuses

A fuse write looks like `--fuses E2:99:FF` plus `--yes-fuses`. Both are needed,
and the parsed values must be valid hex. Wrong fuse bytes can render a board
unresponsive or disable the ISP interface permanently; that is why this is a
second, separate consent rather than one `--yes` covering everything.

MadarForge does not know what your board's correct fuse values are, and does not
pretend to: it validates the format and shows the exact bytes in the printed
command.

## Command preview

Before running, the CLI prints:

```
Programming atmega328p
  command: avrdude -c usbasp -p m328p -U flash:w:build/blink.hex:i
```

The argument vector printed is exactly the vector executed. Verification is on
by default (`--no-verify` opts out, which is the only case where avrdude's `-V`
appears — the flag *disables* the read-back, so it must never be sent by
default); `--verbose` adds `-v`.

## Diagnostics

`avrdude` output is parsed into MadarForge diagnostics (signature mismatch,
device not found, USB permission denied, …) with hints, rather than being dumped
as raw text. The raw log is printed beneath the diagnostics so nothing is hidden
if the parser misses a line.

## Verification status

**The adapter has not been exercised against real hardware by this project.**
The unit tests cover: refusal without consent, refusal of fuses without
consent, refusal of a missing/empty/out-of-tree artifact, the required port for
Arduino-as-ISP, well-formed argument vectors, and fuse formatting.

That is a meaningful baseline, and it is also *not* a hardware verification.
The README and `docs/TESTING.md` list programming as "implemented, untested on
hardware" and no stronger claim is made anywhere.

## Not implemented

- **Debugging.** No GDB/`avr-gdb` session management.
- **Bootloader-specific flows** (Arduino auto-reset timing, `-D` semantics) are
  not automated.
- **Fuse presets per board.** Deliberately absent — see above.
- **Parallel/`-P` port autodetection.** You specify the port.
