# Development

## Requirements

- Rust **1.80** or newer (the workspace sets `rust-version = "1.80"`)
- `avr-gcc`, `avr-libc`, `avrdude`, `simavr` for the full acceptance path
- `cargo-llvm-cov` for coverage (CI installs it)
- On Arch/CachyOS: `pacman -S rust cargo avr-gcc avr-libc avrdude simavr`

## Layout

```
crates/
├── madarforge-core        project model, manifest, templates, diagnostics, app service
├── madarforge-toolchain   tool detection, avr-gcc builds, avrdude adapter, process runner
├── madarforge-avr         device profiles, Intel HEX parsing
├── madarforge-schematic   component library, geometry, nets, netlist, ERC
├── madarforge-avr-sim     simavr launch, event stream, UART decoding, netlist binding
├── madarforge-cli         the `madarforge` binary
└── madarforge-ui          the graphical workbench (egui shell; domain logic stays out)
scripts/                   CI reporting, coverage gate, local pre-flight checks
packaging/                 PKGBUILD (repo root + arch copy), udev rules, validator
```

## Everyday commands

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo build --release --workspace
```

`cargo clippy` runs with `-D warnings` in CI, and the workspace denies
`unsafe_code` crate-wide. Exactly one module (`madarforge-toolchain::sys`) holds
an `#[allow(unsafe_code)]` with a written safety argument for a single
`kill(2)` call — see `docs/ARCHITECTURE.md`.

## Local pre-flight checks

Rust is not always available where you are editing (for example inside a
restricted sandbox). `scripts/local_checks.py` covers the mistakes that do not
need a compiler:

```bash
python3 scripts/local_checks.py            # all checks
python3 scripts/local_checks.py pinned-actions markdown-links
```

| Check | Catches |
|---|---|
| `hex-vectors` | Intel HEX test vectors with wrong checksums |
| `useless-format` | `format!("{ident}")` on a plain identifier |
| `markdown-links` | relative links in docs pointing at files that do not exist |
| `workflow-steps` | duplicate step names inside one CI job |
| `cli-commands` | CLI commands documented but not implemented (and vice versa) |
| `pinned-actions` | GitHub Actions not pinned to a 40-character commit SHA |

Each check has a negative control: it is verified to fail on a real defect, not
just to pass on a clean tree.

## Repository rules that CI enforces

1. **Actions are pinned to commit SHAs.** `actions/checkout@v4` is rejected by
   `pinned-actions`; the tagged SHA plus a `# v7.0.1` comment is the accepted form.
2. **Least privilege.** Workflows declare `permissions: contents: read`.
3. **Warnings are errors.** Clippy runs with `-D warnings`; `cargo fmt --check`
   must be clean.
4. **Coverage is measured and gated.** `scripts/coverage_gate.py` reads the JSON
   summary from `cargo llvm-cov` and fails below 70 %.
5. **No host-dependent tests.** A test may not assert that a tool is *missing*
   because a particular machine lacks it. Assert the property, not the host.
6. **No shell in production code.** External tools take an argv vector, a
   timeout, bounded output and a sanitized environment.

## Working on the simulator

`madarforge-avr-sim` runs simavr 1.6 (Debian/Ubuntu) and 2.x (Arch). Only 2.x
understands `--add-trace`; 1.6 silently swallows the flag and treats the value as
a firmware path. The engine probes `simavr --help` and degrades honestly rather
than assuming. When touching this crate, keep both engines in mind and prefer
tests that assert *what was reported* over tests that assume an engine version.

## Commit style

Short imperative subject lines, with the reason in the body if the change is not
self-evident:

```
fix(erc): a pin is wired only when its net holds more than the pin itself
```

## Rendering the workbench screenshot

`docs/workbench.png` is a screenshot of the **real application**, not a mockup.
It is produced from the actual egui app by an example that boots the workbench,
asks the viewport for a screenshot and writes the PNG:

```bash
xvfb-run -a -s "-screen 0 1440x900x24" \
  env LIBGL_ALWAYS_SOFTWARE=1 GALLIUM_DRIVER=llvmpipe \
  cargo run -p madarforge-ui --example screenshot -- docs/workbench.png
```

The runtime X11/GL libraries winit dlopens (`libxkbcommon-x11-0`, `libgl1-mesa-dri`,
`libegl1`) must be installed; `-dev` packages are not enough. CI runs the same
command in the `workbench UI` job, and `.github/workflows/shot.yml` re-renders
`docs/workbench.png` whenever the UI changes.

That pipeline is worth keeping for a blunt reason: compiling and passing tests
does **not** prove the UI looks right. The first screenshot produced by this
repository showed symbols drawn ten times too large with the supply rail clipped
off-screen — every test was green at the time. Review the PNG, not just the
green check.

The workspace is a single Rust workspace; there is no submodule and no vendored
dependency tree. Generated artifacts (`target/`, `build/`) are ignored, and `Cargo.lock` is
committed because this is a binary workspace: reproducible builds and the
PKGBUILD's `--locked` requirement both depend on it.
