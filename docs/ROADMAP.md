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
| D1 | UI stack | Rust + egui/eframe (single binary, custom-painted editor/schematic/scope) |
| D2 | Editor widget | `egui_code_editor` extended (line numbers, find/replace, C auto-indent) |
| D3 | AVR engine | **Clean-room Rust core** (not simavr FFI): safe, testable, packaging-friendly |
| D4 | Circuit model | Analog-lite nodal solver (LEDs, ADC, scope all work) |
| D5 | Toolchain I/O | `std::process::Command` with arg vectors, stderr → structured diagnostics |
| D6 | Testing | UI-free core crates, `llvm-cov` ≥70 % in CI, headless UI E2E via xvfb |

## Phases

- **Phase 0 — MVP shell:** workspace, project model, editor, compile, flash, PKGBUILD.
- **Phase 1 — Code Wizard:** UART/timers/ADC/PWM/I2C/SPI/LCD/keypad/interrupts templates; register helper.
- **Phase 2 — Simulator:** AVR core + Timer/UART/GPIO/ADC; LED, button, UART terminal, scope.
- **Phase 3 — Schematic:** graphical netlist editor + parts library.
- **Phase 4 — AUR + UX:** PKGBUILD release, docs FA/EN, polish.
