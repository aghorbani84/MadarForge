# MadarForge

An open, clean-room engineering workbench for AVR development on Linux — project
wizard, `avr-gcc` builds, a real schematic model with electrical rule checking,
and simulation of the actual firmware through [simavr](https://github.com/buserror/simavr).

MadarForge is built for **Arch Linux** (CachyOS first), installs without root
privileges beyond the package manager, and never touches hardware implicitly.

> **Status: alpha.** The CLI workbench is functional and covered by an executed
> acceptance test. A graphical workbench **exists and runs**, built on egui, and
> is a *prototype*: it draws, edits, hit-tests and ERC-checks the schematic, but
> the UI stack is **not settled**. `docs/ROADMAP.md` phase 5 requires the
> prototype to be measured against Dioxus and Slint before that decision is made,
> and those measurements do not exist yet. Nothing in this repository claims
> simulation, debugging, programming, or UI-performance support beyond what the
> tables below record as *verified*.

---

## What works today

| Capability | State | Evidence |
|---|---|---|
| Project wizard, 9 AVR templates | **works** | `madarforge new` + acceptance test |
| `avr-gcc` build → ELF/HEX/MAP, flash+SRAM report | **works** | builds executed on CI with avr-gcc 13/14 |
| Toolchain detection (`doctor`) | **works** | unit tests, CI |
| Schematic domain model, netlist export, save/load | **works** | unit tests |
| Electrical rule checking (ERC) | **works** | ERC on the canonical blink schematic: 0 findings |
| Firmware simulation via simavr | **works** | `madarforge simulate`, executed under simavr on CI |
| GPIO → schematic pin observation | **conditional** | requires simavr with `--add-trace`; detected at runtime |
| `avrdude` programming | **implemented, untested on hardware** | argument-vector and safety unit tests |
| Graphical workbench (egui prototype) | **runs, unmeasured** | headless UI tests + a screenshot rendered from the running app (`docs/workbench.png`) |

Coverage is measured, not asserted: CI enforces a **70 % line-coverage gate** and
the current workspace figure is **83.86 %** (`scripts/coverage_gate.py`). It fell
from ~88 % when the UI crate was added — GUI code is the least-covered part of
the workspace, and the number is reported rather than tuned away.

## Install (Arch / CachyOS)

```bash
git clone https://github.com/aghorbani84/MadarForge
cd MadarForge
makepkg -si          # PKGBUILD at the repository root
```

Dependencies pulled in by the package: `avr-gcc`, `avr-libc`, `avrdude`,
`simavr`. Optional: `avr-gdb`, `gtkwave`. Nothing here runs as root, and no
package is installed automatically by the application itself.

### From source

```bash
cargo build --release --workspace
./target/release/madarforge doctor
```

Requires Rust 1.80 or newer, `avr-gcc`, and `avr-libc`.

## Quick start

```bash
# 1. check what the machine provides
madarforge doctor
madarforge devices
madarforge templates

# 2. create and build a project
madarforge new blink --device atmega328p --template blink
madarforge build blink

# 3. schematic + electrical rules
madarforge schematic-demo blink/schematics/blink.json
madarforge erc blink/schematics/blink.json

# 4. simulate the real firmware
madarforge simulate blink/schematics/blink.json --seconds 3

# 5. program (never implicit; prints the full command first)
madarforge flash blink --hex blink/build/blink.hex \
  --programmer usbasp --port /dev/ttyUSB0 --yes
```

Every command accepts `--help`. The CLI is the supported interface; a GUI is
under development.

## Design rules this project holds itself to

- **No fake hardware.** A component is *drawn*, *electrically valid*,
  *simulatable* or *hardware-verified* — four distinct tiers, never conflated.
  A symbol's existence never implies simulation support.
- **argv only.** External tools are always executed as argument vectors with a
  timeout, bounded output, and a sanitized environment. No shell concatenation.
- **No implicit hardware access.** Flashing requires an explicit request and
  prints the target, port and file first. Fuse changes need separate consent.
- **Measured claims.** Performance and coverage numbers come from executed
  measurements recorded in this repository.
- **Host-independent tests.** Tests assert facts that hold on any machine, so a
  green run means the software works — not that the runner happened to lack a tool.

## Limitations and what is not implemented

- **The graphical workbench is a prototype, and its stack is not settled.** It
  exists (`cargo run -p madarforge-ui`), and the schematic model behind it is
  UI-independent, so the UI really can be replaced without reshaping it. But
  ROADMAP phase 5 requires Dioxus, egui and Slint to be measured on latency,
  pan/zoom, large-schematic paint cost, memory and keyboard behaviour before the
  stack is declared settled. Those measurements have not been made, so the
  README does not claim a chosen UI stack. The frame-time figure shown in the
  app is a live egui counter, not a cross-framework benchmark.
- **Pin tracing needs a modern simavr.** Debian 12's simavr 1.6 has no
  `--add-trace`. MadarForge detects this and reports
  `pin tracing: unavailable` instead of failing or pretending. Arch's simavr
  (2.x) supports it. UART console output works on both.
- **Programming is unverified on real hardware.** The adapter, safety rules and
  argument construction are unit-tested; no board has been flashed by this
  project's own CI, and it does not claim otherwise.
- **Debugging is not implemented.** No GDB integration ships yet.
- **ARM, RISC-V and ESP32 are out of scope** until an equivalent verification
  path exists for them.
- **Only ATmega328P is `Verified`.** `madarforge devices` also lists ATmega32,
  ATmega16 and ATtiny85, but each is marked `Partial` with the specific reason
  code in `McuProfile::sim_support`. Only 328P carries executed evidence.

## Documentation

| Document | Contents |
|---|---|
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | crate boundaries, data flow, design decisions |
| [docs/ROADMAP.md](docs/ROADMAP.md) | phases 0–5 and exit criteria |
| [docs/AVR.md](docs/AVR.md) | toolchain, templates, build artifacts |
| [docs/SCHEMATIC.md](docs/SCHEMATIC.md) | schematic model, nets, ERC rules, support tiers |
| [docs/SIMULATION.md](docs/SIMULATION.md) | simavr integration, tracing, measured limits |
| [docs/HARDWARE_PROGRAMMING.md](docs/HARDWARE_PROGRAMMING.md) | avrdude adapter and its safety rules |
| [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) | build, test, local checks, CI |
| [docs/TESTING.md](docs/TESTING.md) | test layers and the acceptance scenario |
| [docs/SECURITY.md](docs/SECURITY.md) | threat model and enforcement points |
| [docs/THIRD_PARTY.md](docs/THIRD_PARTY.md) | dependencies, licenses, SBOM |
| [docs/INSTALLATION.md](docs/INSTALLATION.md) | install paths for Arch and from source |
| [CONTRIBUTING.md](CONTRIBUTING.md) | contribution rules |
| [CHANGELOG.md](CHANGELOG.md) | what changed, per release |

## License

GPL-3.0-or-later (see `LICENSE`); the MIT license text is included for the
parts that are dual-licensed (see `LICENSE-MIT`). Third-party components keep
their own licenses — see [docs/THIRD_PARTY.md](docs/THIRD_PARTY.md).
