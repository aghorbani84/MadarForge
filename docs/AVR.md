# AVR support

This document records what MadarForge does for AVR targets, and — as
importantly — which parts of that are verified.

## Verified targets

| Device | `--device` id | avrdude part | simavr core | Simulation |
|---|---|---|---|---|
| ATmega328P | `atmega328p` | `m328p` | `atmega328p` | **Verified** |
| ATmega32 | `atmega32` | `m32` | `atmega32` | Partial |
| ATmega16 | `atmega16` | `m16` | `atmega16` | Partial |
| ATtiny85 | `attiny85` | `t85` | `attiny85` | Partial |

`Verified` means CI executed the whole chain for that part: wizard → `avr-gcc`
build → ELF/HEX → simavr run. `Partial` means an upstream simulator core exists
but MadarForge has not executed the end-to-end path for it. Only the ATmega328P
is claimed as a supported target today. The distinction lives in code
(`McuProfile::sim_support`) and is printed by `madarforge devices`.

## Toolchain detection

`madarforge doctor` probes each tool by executing it with `--version` (no shell,
5 s timeout, 8 KiB output cap, sanitized environment) and reports one of three
states per tool: `Ready { path, version }`, `NotExecutable { path }`, `Missing`.

| Tool | Required for | Missing-tool severity |
|---|---|---|
| `avr-gcc` | build | error |
| `avr-objcopy` | build (HEX) | error |
| `avr-size` | build (memory report) | error |
| `avr-ld`, `avr-as` | build | error |
| `avrdude` | programming | error |
| `simavr` | simulation | error |
| `avr-gdb` | debugging (not implemented) | warning |

Detection searches an ordered list of roots: any custom roots you pass, then
`PATH`. Custom roots are searched **first**, so a locally built toolchain is
found without root access and without touching `/usr`. Nothing is installed by
MadarForge; `doctor` prints the Arch package name to install instead.

A tool whose version string cannot be parsed is still reported `Ready` with a
`MF1003` warning rather than being silently dropped — the executable exists and
runs, so claiming it is missing would be the bigger lie.

## Project layout

A project is a directory containing a manifest and a source tree:

```
blink/
├── madarforge.toml        # schema v1 manifest
├── src/
│   └── main.c             # (or main.S for the assembly template)
├── schematics/
│   └── blink.json         # created by `schematic-demo`, optional
└── build/                 # generated artifacts
    ├── blink.elf
    ├── blink.hex
    └── blink.map
```

The manifest is written atomically (temp file + rename) so a crash cannot leave a
truncated file, and every path in it is stored **relative** to the project root.

## Templates

Nine templates ship today. Each one is compiled for real in CI — a template that
does not compile is a bug, not a stub.

| Template id | Kind | Peripheral coverage |
|---|---|---|
| `blink` | C | digital output |
| `blink-asm` | AVR assembly | digital output, `_SFR_IO_ADDR` |
| `gpio-input` | C | digital input |
| `button-interrupt` | C | `ExtInt0` |
| `ext-interrupt` | C | `ExtInt0` |
| `timer` | C | `TimerCtc` |
| `pwm` | C | `Pwm` |
| `uart` | C | `Usart` |
| `adc` | C | `Adc` |

Templates are gated per device: each template declares the `Peripheral`
capabilities it needs, and each device declares the capabilities it has
(`DEVICE_CAPABILITIES` in `madarforge-core/src/templates.rs`). A template
requiring a peripheral the device lacks is not offered.

Assembly note: `sbi`/`cbi` need an I/O-space address (0–31), while `DDRB`/`PORTB`
are data-space addresses (0x24/0x25). Writing `sbi DDRB, 5` makes `avr-as` fail
with *operand out of range: 37*. The shipped template therefore uses
`#define __SFR_OFFSET 0x00` plus `_SFR_IO_ADDR(DDRB)`, which is the form that
compiles and was verified with avr-gcc 13 and 14.

## Build

`madarforge build <path>` runs `avr-gcc` once per configured source with an
explicit argument vector and writes artifacts into `build/`:

| Artifact | Produced by |
|---|---|
| `<stem>.elf` | `avr-gcc` link |
| `<stem>.hex` | `avr-objcopy -O ihex` |
| `<stem>.map` | linker `-Map` |
| flash / SRAM report | `avr-size` output parsing |

Debug and release profiles differ only in optimisation flags and symbols; both
produce the same artifact set. Compiler diagnostics are parsed from stderr into
`Diagnostic { severity, code, message, file, line, hint }` so the CLI (and
later the UI) can navigate to them instead of showing raw text.

## Limitations

- No linker-script editing, no `avr-gcc` plugin support.
- No build cache or incremental compilation beyond what `avr-gcc` itself does.
- Debugging (GDB) is not implemented; `avr-gdb` is detected but unused.
- Only the templates above have been compiled; arbitrary user code is expected
  to work but is not covered by CI.
