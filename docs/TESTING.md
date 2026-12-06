# Testing

Two rules govern testing here:

1. **A test that has not been executed is not a passing test.** Features whose
   tests have not run are described as incomplete, not as done.
2. **A test must fail on a real defect.** Where a check can pass vacuously, it
   gets a negative control that proves it can fail.

## Layers

| Layer | Location | Uses real tools? | Purpose |
|---|---|---|---|
| Unit | `#[cfg(test)]` in each crate | no | geometry, nets, HEX parsing, argv construction, parsing |
| Integration (CLI) | `crates/madarforge-cli/tests/e2e_*.rs` | **yes** | wizard → build → ERC → simulate |
| Acceptance | `scripts/e2e-acceptance.sh` | **yes** | the full scripted scenario |

The CLI tests deliberately exercise the installed `avr-gcc` and `simavr`. They
resolve the binary through `CARGO_BIN_EXE_madarforge` with a fallback to the
target directory, and they skip — loudly, via `MADARFORGE_ALLOW_MISSING_ENGINE` —
only where a tool genuinely cannot exist.

## Unit tests worth knowing about

- **Intel HEX**: checksums are recomputed independently in Python before being
  committed; a vector with a wrong checksum is rejected, a record with an
  unsupported type is rejected, a missing EOF is an error, and a read past the
  end returns the erased flash value `0xFF`. The expected bytes for
  `read(14, 4)` were derived from the payload (`0x3E, 0x00, 0xFF, 0xFF`), not
  guessed.
- **Nets and ERC**: the canonical Blink schematic is asserted to resolve to
  exactly three nets with no ERC errors, and PB5 must not be shorted to VCC.
  This caught a genuine geometry bug where a routed lane crossed a pin row.
- **Process runner**: timeout kills the child **process group** (verified by a
  `sh -c 'sleep 5 & wait'` fixture that would otherwise stall for the full sleep),
  output is truncated at the cap, and arguments containing `; rm -rf /` are
  passed through as a single argv element and arrive intact.
- **avrdude adapter**: fixes the argv contract — `-V` *disables* verification and
  must not appear unless explicitly requested.

## The acceptance scenario

`scripts/e2e-acceptance.sh` runs against a temporary directory and fails on the
first divergence. The steps it actually performs:

1. `devices` — list verified devices
2. `doctor` — detect the toolchain and report per-tool status
3. `new` for Blink, UART and the assembly template
4. build **every** template with real `avr-gcc` (eight builds, each logged)
5. build the assembly template separately (different toolchain path)
6. build the Blink project that will be simulated
7. `schematic-demo` — write the canonical Blink schematic
8. `erc` — must report **0 findings** on that schematic
9. `simulate` the Blink ELF on the real engine for 5 s, under
   `timeout -k 5 30` so a hung engine fails the step
10. pin tracing must be either `traced: PB5` **or** explicitly
    `pin tracing: unavailable` — no third outcome is accepted
11. `schematic-demo` for the UART project and a 3 s UART run
12. `flash` **without** `--yes` must be refused

CI runs the script with `continue-on-error`, captures the log, and a separate
"Acceptance report" step greps for `ALL ACCEPTANCE STEPS PASSED`. That split
exists because job logs are not reliably readable from this environment; the
report step converts the log into annotations, which are.

Note what the script does *not* do: it never flashes hardware, never writes
fuses, and never requires root.

## CI jobs

| Job | Gates |
|---|---|
| `cargo fmt` | formatting |
| `clippy + test + coverage` | clippy `-D warnings`, full test suite, 70 % coverage gate |
| `end-to-end (wizard → build → ERC → simulate)` | acceptance scenario against real tools |
| `PKGBUILD validation (Arch container)` | `bash packaging/arch/validate.sh` inside Arch Linux |

Measured on the current tree: **all tests pass**, workspace line coverage
**88.79 %**, acceptance scenario green, PKGBUILD structure valid.

## What is *not* tested

- **Hardware.** No board is flashed by CI. Programming is unit-tested, not
  hardware-verified, and is documented as such.
- **GUI.** There is no GUI yet.
- **All nine templates on every device.** Templates are compiled for the default
  device; per-device gating is unit-tested but not compiled per device.
- **simavr 2.x tracing.** CI runs a 1.6 engine, so the "edges observed" branch is
  exercised only when an engine advertises support. The unavailable branch is
  exercised and asserted.

## Reproducing locally

```bash
cargo test --workspace --all-targets
bash scripts/e2e-acceptance.sh      # needs avr-gcc + simavr
cargo llvm-cov --workspace --summary-only --json > coverage.json
python3 scripts/coverage_gate.py coverage.json 70
```
