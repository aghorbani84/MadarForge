# MadarForge — Architecture

> **مدارفورج** /madar-fordj/ — *madar* (مدار) = circuit, *forge* = where things are built.
> An integrated, GPLv3, **100% Rust** IDE for AVR microcontrollers on Linux (Arch-first).

Status: **design** · Owner: project authors · License: GPL-3.0-or-later

---

## 1. Goals and non-goals

### Goals (from the task brief)

| # | Requirement | Notes |
|---|---|---|
| G1 | Single app: editor + project manager + code wizard | egui-native, no external editor |
| G2 | avr-gcc / avr-libc compile integration | no shell injection, structured diagnostics |
| G3 | avrdude program/debug integration (USBasp, USBtiny, STK500, Arduino-as-ISP) | bus/device discovery, safe args |
| G4 | In-app schematic editor + multi-instance circuit simulation | parts → nets → netlist |
| G5 | Real-time AVR core simulation, part library, virtual oscilloscope + serial terminal | own clean-room AVR core |
| G6 | One-command install on Arch Linux (`makepkg -si` / `yay -S madarforge`) | valid PKGBUILD |
| G7 | Blink wizard project for ATmega32 in < 2 min; compile+flash; Blink+UART demo simulated | acceptance criteria E2–E4 |
| G8 | ≥ 70 % core coverage; docs in FA/EN; AUR packaging | acceptance criteria E5–E6 |
| G9 | Clean-room: public datasheets + open-source references only | no reverse engineering |

### Non-goals for v1

- Debugging *running hardware* (no gdb-remote / debugWIRE in v1; planned v2 via `avr-gdb`).
- ARM/ESP/RP2040 targets; Windows/macOS builds (code keeps them buildable, not tested).
- Full analog SPICE. The simulator is **digital + simple analog models** (LED V-I, pull-ups, RC, PWM averaging).
- Instruction-accurate **cycle** interleaving between *multiple MCUs* (v1 interleaves one instruction at a time; deterministic but not sub-cycle precise across chips).

---

## 2. Key architecture decisions (3 options each)

### D1 — Language & GUI framework

The brief requires the UI stack to be **prototyped and measured** rather than
picked on reputation. Dioxus Desktop is the initial candidate; egui and Slint are
the comparison set.

| Option | Pros | Cons | State |
|---|---|---|---|
| **A. Dioxus Desktop** (initial candidate) | Declarative RSX components; CSS-like styling suits an "industrial sci-fi" skin; hot-reload; native menus and accessibility | Yet to be validated for pan/zoom latency, large-schematic painting and memory | **selected, not yet measured** |
| B. `egui`/`eframe` | Trivial custom painting; immediate mode; smallest dependency surface | Weaker native-widget story and a11y; declarative styling is manual | not selected |
| C. `slint` | Native widgets, good a11y, small binaries | Extra toolchain; canvas/painter less mature for CAD-style surfaces | not selected |

**Current state: A is the working choice, and this document does *not* claim it
has been measured.** No benchmark, latency figure or memory number for any of the
three stacks is recorded in this repository, because none has been run yet.
Recording those measurements — latency, pan/zoom smoothness, large-schematic
paint cost, memory, keyboard handling — is the gate before the UI stack is
declared settled (`docs/ROADMAP.md`, Phase 4).

The domain model is deliberately **UI-independent** so this decision stays
reversible: every crate except the UI shell has no GUI dependency at all.

### D2 — Code editor widget

| Option | Pros | Cons |
|---|---|---|
| **A. `egui_code_editor`** (chosen, extended) | Small, proven in egui apps, syntax highlight via simple rules | No LSP-grade features (no semantic completion) |
| B. Embed `Helix`/`kakoune` core | Expert editing power | Process/IPC mapping to UI, heavyweight, unstable API |
| C. Custom rope editor from scratch | Total control | Months of work, re-implements cursor/undo/scroll |

**Decision: A**, plus our own additions: line numbers, bracket/auto-indent for C, Ctrl+/ toggle comments, find & replace, and a *device register helper* panel (ATmegaSnippets, datasheet-derived).

### D3 — AVR simulation engine

| Option | Pros | Cons | Decision |
|---|---|---|---|
| **A. Integrate `simavr` as a subprocess** (chosen) | Mature, accurate, real peripheral models, actively maintained; process isolation keeps `unsafe` at zero; GPL-3.0-compatible | Requires the system package; pin tracing needs simavr ≥ 2.x; pipe-based event stream rather than in-process calls | **chosen and implemented** |
| B. Link `simavr` via FFI/`build.rs` | Lower latency, direct hooks | C dependency in the build, `unsafe` FFI across the boundary, duplicated board model | rejected |
| C. Write a clean-room Rust AVR core | Fully self-contained, no external process | Years of work to reach peripheral fidelity; guaranteed accuracy gap vs simavr; every claim would be unverifiable against real silicon behaviour | rejected |

**Decision: A, and it is already built.** An earlier revision of this document
proposed C; that was superseded. MadarForge does not ship a home-grown AVR core,
and this document must not imply one exists.

Consequences that are accepted and visible in the code:

- simulation requires the `simavr` package (Arch dependency; detected at runtime
  and reported honestly when absent);
- the engine's capability is **probed**, not assumed — `--add-trace` exists only in
  simavr ≥ 2.x, so the CLI reports `pin tracing: unavailable` on 1.6 rather than
  failing or pretending;
- the simulator is a separate process, so a crashing guest cannot take the
  workbench down with it.

### D4 — Circuit model & solver

| Option | Pros | Cons |
|---|---|---|
| A. Event-driven logic levels per net | Simple | Breaks analog parts (LED brightness, PWM filters, ADC input, resistors) |
| **B. Analog-lite netlist solver** (chosen) | LED/LCD/ADC/oscilloscope all work; still testable | More math (Norton/MNA solution) |
| C. Full SPICE (`ngspice` FFI) | Real analog | Massive overkill, FFI, heavy dependency |

**Decision: B.** A modified-**nodal** solver with a sparse 1 Ω/Node incidence (`Circuit::solve()`), where each part contributes conductance + current source; digital pins become ideal voltage sources (nA-series resistor) or Hi-Z; ADCs read solved node voltage. Complexity O(n³) on ≤ a few hundred nodes per frame → trivial.

### D5 — Process integration for toolchain

| Option | Pros | Cons |
|---|---|---|
| **A. `std::process::Command` with explicit arg vectors** (chosen) | Zero shell injection, captured stderr parsed into structured diagnostics | Must model invocation per tool |
| B. `duct`/`shell-words` | Convenient | Shell parsing = injection surface, locale issues |
| C. In-process AVR compiler | Impossible scope | — |

**Decision: A.** `madar-toolchain` has `Compiler` and `Programmer` traits; every invocation is `(program, Vec<OsString>)`; we ship a `MockTool` for tests. avrdude is driven in `-C`-explicit config form; detection of `bus:device` is parsed from `avrdude -c <prog>` output (public, stable format).

### D6 — Testing strategy for a GUI app

- All logic in library crates with **no UI dependency**; lib tests cover ≥ 70 % (llvm-cov).
- GUI is a thin `madar-app` shell; simulated by driving `App`'s state machine headlessly (`headless` integration harness that instantiates the app state, applies actions, renders via egui's tessellator).
- End-to-end acceptance (E2–E4) automated in CI with `xvfb-run` and generated screenshots to `artifacts/`.

---

## 3. Crate graph

```
madar-app  (bin: madarforge)  ── egui/eframe, panels, dialogs, headless runner
   │
   ├── madar-core      (project model, config, code templates/wizard, diagnostics)
   ├── madar-toolchain (avr-gcc, avrdude, discovery, build pipeline, flashes)
   ├── madar-sim       (AVR core, peripherals, netlist solver, parts, MCU model)
   └── madar-ui-kit    (theme, shared widgets: code editor, scope, terminal, canvas)
```

Dependency rule: **`madar-ui-kit` and `madar-app` may not be depended upon by core/sim/toolchain.** Core crates are `no-UI`, deterministic, IO-thin (path in, struct out).

```
src/
├── Cargo.toml                 (workspace)
├── crates/
│   ├── core/                  project, config, wizard templates, diagnostics
│   ├── toolchain/             compile/flash pipeline + tool discovery
│   ├── sim/                   AVR core, peripherals, netlist, parts, MCU models
│   ├── ui-kit/                editor widget, scope, terminal, canvas helpers
│   └── app/                   eframe shell, panes, dialogs, binary
├── packaging/arch/PKGBUILD
├── assets/  icons, icons.rgba, part symbols (.svg)
├── docs/    architecture, user guide (fa/en), roadmap
└── tests/   integration + headless UI harness
```

---

## 4. Runtime data flow

```
        ┌──────────────┐   save    ┌─────────────────┐
        │  Editor/Wizard├─────────►│ project.mfp (TOML)│
        └──────┬───────┘           └─────────────────┘
               │ build
               ▼
   madar-toolchain: avr-gcc -mmcu=... -Os ...  ─► build/<name>.elf/.hex
               │                                   │ stderr → Vec<Diagnostic>
               │ flash                             │ load (Intel HEX)
               ▼                                   ▼
   avrdude -c usbasp -p m32 -U flash:w:...    madar-sim::Firmware
                                                    │
      schematic ─► Circuit (parts, nets) ──────────►│
                                                    ▼
                             SimulationEngine::tick(Δt)
                               ├─ AvrCore::run_cycles()
                               ├─ Circuit::solve()  (analog-lite)
                               ├─ peripherals: Timer/PWM/ADC/UART/SPI/I2C/INT/EEPROM/WDT
                               └─ sinks: LCD, 7-seg, servos, scope probes, serial terminal
```

---

## 5. AVR core (clean-room) scope

Public sources only: Microchip/Atmel **AVR Instruction Set Manual**, **ATmega32/16/328P/ATtiny datasheets**, and open-source projects (simavr, avr-libc headers) as *behavioral references*.

- **Instruction set:** classic AVR (AVRe, ~131 opcodes): arithmetic/logic, mov/MUL, branch/bit ops, load/store incl. LDD/STD/LDS/STS, push/pop, RJMP/IJMP/JMP/CALL/RET/RETI, SPM/LPM/ELPM (flash read), SLEEP/WDR/SEI/CLI, BSET/BCLR, IN/OUT/SBI/CBI/SBIC/SBIS.
- **Memory:** 32 regs, I/O 0x00–0x5F, SRAM, 2–8 KB flash, 1–2 KB SRAM, 512 B–1 KB EEPROM per model.
- **Cycle model:** per-instruction base cycles + skip cycles; used by Timer counters exactly like hardware.
- **Timing:** firmware events scheduled on a virtual clock; UART baud generation from `UBRR`; Timer prescalers and CTC/PWM/compare-match ints.
- **Peripherals (v1):** GPIO×many, Timer0/1/2, PWM (Fast/Phase-correct), USART, SPI, TWI(I2C master), ADC (10-bit), INT0/1, WDT, EEPROM, SLEEP modes.
- **Device models:** ATmega16, ATmega32, ATmega328P, ATtiny25/45/85, ATtiny2313.

Correctness harness: avr-gcc-compiled reference programs (blink, timer ISR, UART echo, ADC read, LCD nibble driver) asserted against expected traces; cross-checked with simavr where available in CI (optional job).

---

## 6. Circuit model

- `Part`: stable id, type id, position, orientation, property map (e.g. `color=red`, `value=220Ω`).
- `Net`: union-find over pin connect points; wires and part pins join nets.
- `Circuit::solve()`: nodal analysis; pins from MCUs are `Drive::Push(3.3/5V) | HiZ | PullUp`; each part is a `Stamp` (conductance matrix + current vector). Outputs: node voltages + branch currents; LED brightness from current; 7-seg/LCD from drive pins.
- **Parts v1:** LED, resistor, capacitor, button, switch, potentiometer, 7-seg (CA/CC), HD44780 LCD (4/8-bit), DC motor, servo, stepper (ULN2003), buzzer, DHT11 (simplified), LDR, thermistor, oscilloscope probe, SPI/I2C sensors (simple register models), UART terminal, VCC/GND.

---

## 7. Quality plan

| Layer | Tool | Target |
|---|---|---|
| Unit tests | `cargo test --workspace` | all core + sim + toolchain logic |
| Coverage | `cargo llvm-cov --workspace` | **≥ 70 % lines** on core/sim/toolchain/wizard |
| Lint | `cargo clippy -- -D warnings`, `cargo fmt --check` | clean |
| E2E | headless app harness under `xvfb` + screenshot artifacts | E2–E4 scenarios |
| Packaging | `makepkg --printsrcinfo` validation in CI (container `archlinux`) | PKGBUILD valid |

---

## 8. Delivery plan

| Phase | Deliverable | Acceptance |
|---|---|---|
| **0** | Workspace + editor + project model + compile + flash + PKGBUILD | build Blink for ATmega32 from UI, flash via USBasp path (mocked hardware in CI) |
| **1** | Code Wizard + diagnostics panel + syntax highlighting + register helper | wizard project < 2 min |
| **2** | Simulation engine + LED/UART parts + virtual serial terminal + scope | Blink + UART Echo demo runs |
| **3** | Schematic editor + expanded library + persistence | drag/drop circuit, wire, run |
| **4** | AUR packaging polish, docs FA/EN, UX, releases | `yay -S madarforge`, docs complete |

Reporting: after every phase → progress report + demo artifact (screenshot / short capture) + questions for feedback.
