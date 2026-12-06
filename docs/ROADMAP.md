# MadarForge — Roadmap & Phase Gate

State: **Architecture proposal ready for approval** · License **GPL-3.0-or-later**

## Honest environment note (read first)

This workspace is a Debian sandbox, **not** your Arch desktop. During reconnaissance:

- `rustc`/`cargo`, `avr-gcc`, `avrdude`, `Xvfb` are **not installed** here;
- `crates.io`, `static.rust-lang.org` and Debian mirrors are **blocked**, so a Rust toolchain cannot be installed locally;
- **npm, PyPI and GitHub are reachable**, and `gh` has admin on this repo.

Therefore all Rust code will be written here and **compiled, tested and coverage-checked on GitHub Actions** (rustc 1.100.1, avr-gcc 14.3.0 — verified working). The visual GUI prototype demo will ship as a self-contained HTML artifact you can open in a browser; your real desktop build is produced by the PKGBUILD on Arch (or an AppImage). This does not change the deliverable — it changes where the compiler runs.

## Decisions requested (from ARCHITECTURE §2)

| ID | Decision | Chosen |
|----|----------|--------|
| D1 | UI stack | **Dioxus Desktop (candidate, not yet measured)** — domain model is UI-independent so this stays reversible |
| D2 | Editor widget | to be decided *after* D1 is measured; no editor dependency is committed yet |
| D3 | AVR engine | **simavr as a subprocess** — implemented, capability-probed, no `unsafe` |
| D4 | Circuit model | netlist + ERC implemented; analog solve **not** implemented |
| D5 | Toolchain I/O | `std::process::Command` with arg vectors, stderr → structured diagnostics |
| D6 | Testing | UI-free core crates, `llvm-cov` ≥70 % in CI, headless UI E2E via xvfb |

## Phases

- **Phase 0 — MVP shell:** workspace, project model, editor, compile, flash, PKGBUILD.
- **Phase 1 — Code Wizard:** UART/timers/ADC/PWM/I2C/SPI/LCD/keypad/interrupts templates; register helper.
- **Phase 2 — Simulator:** AVR core + Timer/UART/GPIO/ADC; LED, button, UART terminal, scope.
- **Phase 3 — Schematic:** graphical netlist editor + parts library.
- **Phase 4 — AUR + UX:** PKGBUILD release, docs FA/EN, polish.
- **Phase 5 — UI measurement gate:** prototype the workbench in Dioxus, egui and
  Slint; record latency, pan/zoom, large-schematic paint cost, memory and
  keyboard behaviour; *then* fix the stack. No stack is declared settled before
  this evidence exists.
