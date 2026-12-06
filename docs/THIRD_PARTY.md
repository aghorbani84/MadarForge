# Third-party components and licenses

MadarForge itself is **GPL-3.0-or-later**. This file lists what it depends on and
under which terms, so the obligation is auditable without reading `Cargo.lock`.

## Rust dependencies

All are ordinary crates.io releases. None are vendored, patched, or forked.

| Crate | Version | Used by | License |
|---|---|---|---|
| `serde` | 1.0 | core, toolchain, schematic, cli | MIT OR Apache-2.0 |
| `serde_json` | 1.0 | schematic | MIT OR Apache-2.0 |
| `toml` | 0.8 | core | MIT OR Apache-2.0 |
| `thiserror` | 1.0 | all crates | MIT OR Apache-2.0 |
| `libc` | 0.2 | toolchain (`sys` only) | MIT OR Apache-2.0 |
| `tempfile` | 3 | dev-dependency (tests) | MIT OR Apache-2.0 |

`Cargo.lock` pins the full transitive tree; `cargo tree` reproduces it and
`cargo metadata` produces the machine-readable inventory.

### Why `libc` is present

Only to send `SIGKILL` to a child **process group** (`kill(-pgid, SIGKILL)`).
Rust's standard library exposes only `Child::kill`, which leaves grandchildren —
compiler helpers, assembler sub-processes — running and holding pipes open. The
call is confined to `madarforge-toolchain::sys` with a documented safety
argument; every other crate and module denies `unsafe_code`.

## External programs (not bundled, not redistributed)

MadarForge *invokes* these; it does not ship or link them. They are detected at
runtime and their absence is reported, never worked around.

| Program | Role | License | Notes |
|---|---|---|---|
| `avr-gcc` (GCC) | compiler/linker | GPL-3.0-or-later with GCC runtime exception | user's system package |
| `avr-libc` | AVR C library | BSD-style (per-file) | user's system package |
| `avr-binutils` (`avr-objcopy`, `avr-size`, `avr-ld`, `avr-as`) | object tooling | GPL-3.0-or-later | user's system package |
| `avrdude` | device programming | GPL-2.0-or-later | invoked, never silently |
| `simavr` | AVR simulation | GPL-3.0-or-later | subprocess, argv only |
| `avr-gdb` | debugging (not implemented) | GPL-3.0-or-later | detected only |
| `gtkwave` | waveform viewing (optional) | GPL-2.0-or-later | not invoked yet |

Because these are executed as separate processes rather than linked, MadarForge's
own license is not affected by theirs. Distribution of *MadarForge* through the
AUR pulls them in as package dependencies; it does not vendor their sources.

## Github Actions used by CI

Pinned to immutable commit SHAs (a tag can move; a SHA cannot):

| Action | Pinned version | License |
|---|---|---|
| `actions/checkout` | `3d3c42e5…` (v7.0.1) | MIT |
| `Swatinem/rust-cache` | `d1527c8f…` (v2.9.3) | MIT OR Apache-2.0 |
| `actions/upload-artifact` | `cf430e03…` (v7.0.2) | MIT |

`scripts/local_checks.py` refuses any unpinned `uses:` line.

## Datasheets and reference material

Device facts (flash/SRAM/EEPROM sizes, register addresses, pin functions) come
from public manufacturer datasheets — Microchip ATmega328P, ATmega32, ATmega16
and ATtiny85 documents. No vendor library code, no proprietary symbol library and
no reverse-engineered asset is included. See `docs/ARCHITECTURE.md` for the
clean-room statement.

## SBOM

There is no generated SBOM file in the tree yet. Reproduce the current inventory
with:

```bash
cargo metadata --format-version 1 | jq -r '.packages[] | "\(.name) \(.version) \(.license)"'
```

Generating a CycloneDX document as a CI artifact is on the roadmap; it is listed
there as *not yet produced* rather than claimed.
