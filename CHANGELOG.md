# Changelog

All notable changes are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project aims at
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). While the version is
`0.x`, anything may change; breaking changes are still listed explicitly.

## [Unreleased]

### Added

- Documentation set: architecture, roadmap, AVR support, schematic model,
  simulation, hardware programming, development, testing, security, third-party
  inventory and installation guide.
- `scripts/coverage_gate.py` — reads the JSON summary from `cargo llvm-cov` and
  fails CI below the 70 % line-coverage gate.
- `pinned-actions` local check — refuses any GitHub Action not pinned to a
  40-character commit SHA, with a negative control.
- `Schematic::route` — builds orthogonal L-shaped wires and skips degenerate
  segments, replacing hand-written two-segment routing in tests.
- `SimLaunch::trace_capability` / `without_tracing` — the simulator asks the
  engine whether `--add-trace` exists instead of assuming it.

### Fixed

- **avrdude verification was inverted.** `-V` disables the automatic read-back,
  yet it was emitted when `verify: true`. It is now sent only for an explicit
  `--no-verify`, with a unit test locking the contract.
- **Timeouts leaked child processes.** Killing only the direct child left compiler
  helpers holding pipes, stalling the caller for the child's full lifetime. The
  child now gets its own process group and the whole group is killed.
- **Startup race with freshly written executables.** `execve` returns `ETXTBSY`
  when any process holds the file open for writing; test helpers and the tool
  runner now retry briefly and boundedly. `ErrorKind::ExecutableFileBusy` is Rust
  1.83+, so the errno is compared numerically to keep the 1.80 MSRV.
- **ERC reported "no power source" for an unwired power pin.** A freshly placed
  MCU has unconnected VCC/GND; that is an unconnected-pin situation, not a fatal
  supply conflict. The rule now requires the net to be wired.
- **ERC could never report an unconnected pin.** `resolve_nets` gives every pin a
  net because a position is always an anchor, so "has a net" was always true. A
  pin now counts as wired only when its net holds another pin or a wire.
- **Pin-level noise for unwired parts.** Dropping a component on the canvas no
  longer emits a warning per pin before it takes part in a circuit.
- **Canonical Blink schematic shorted PB5 to VCC.** A wire lane was routed across
  the VCC pin row. Re-routed, and asserted by a test that the netlist is exactly
  `{PB5,R1.1}`, `{R1.2,D1.A}`, `{D1.K,GND.IN}`.
- **Assembly template could not compile.** `sbi DDRB, 5` fails with
  *operand out of range: 37* because `DDRB` is a data-space address. The template
  uses `#define __SFR_OFFSET 0x00` with `_SFR_IO_ADDR(...)`.
- **Project creation hardcoded `src/main.c`**, breaking the assembly template. The
  configured primary source is now written from its declared extension.
- **CI report script exited 1 on clean logs**, masking annotations due to
  `pipefail` and unmatched `grep`. Gates now decide their exit code explicitly.
- **Coverage read 0 %.** The human-readable table's last column can be a branch
  placeholder, so column counting picked the wrong field. The gate reads the JSON
  summary instead.
- **Host-dependent tests.** Toolchain-detection tests asserted that tools were
  *missing*, which fails on a runner that has `avr-gcc` 14.3. They now assert
  properties that hold anywhere.
- Intel HEX test vectors: checksums recomputed independently; the missing-EOF case
  strips the EOF record; `read(14, 4)` expects the payload bytes
  `0x3E, 0x00, 0xFF, 0xFF`.

### Changed

- GitHub Actions pinned to commit SHAs (`checkout` v7.0.1, `rust-cache` v2.9.3,
  `upload-artifact` v7.0.2).
- `simavr` without `--add-trace` now prints `pin tracing: unavailable` and runs
  with UART console output, instead of failing or silently pretending.
- Only pins that drive a load are bound for tracing; a pin alone in its net has no
  schematic meaning.

## [0.1.0] — initial workspace

### Added

- Six-crate Rust workspace: `core`, `toolchain`, `avr`, `schematic`, `avr-sim`,
  `cli`.
- Project wizard with nine templates, versioned `madarforge.toml` manifest,
  atomic saves, relative-path enforcement.
- `avr-gcc` build orchestration producing ELF/HEX/MAP plus a flash/SRAM report.
- Toolchain detection with per-tool status and install hints.
- Schematic domain model: components, pins, nets, junctions, wires, netlist
  export, electrical rule checking, versioned JSON scenarios.
- simavr integration as a subprocess: bounded event stream, UART decoding,
  capability-detected pin tracing.
- `avrdude` adapter with explicit consent, artifact containment and fuse gating.
- CLI: `devices`, `templates`, `new`, `doctor`, `build`, `erc`,
  `schematic-demo`, `simulate`, `flash`.
- CI: fmt, clippy + tests + coverage, end-to-end acceptance on real tools, and
  PKGBUILD validation in an Arch container. Arch package, udev rules, GPL-3.0 and
  MIT license texts.

### Notes

- The graphical workbench is **not** part of this release. The domain model is
  UI-independent so the UI can be added without reshaping it.
- Programming is implemented and unit-tested but **not verified on hardware**.
- Only ATmega328P carries executed end-to-end evidence.
