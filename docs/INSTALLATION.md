# Installation

Primary target: **Arch Linux and CachyOS**. Other distributions work from source
but are not packaged here.

## Arch / CachyOS (package)

```bash
git clone https://github.com/aghorbani84/MadarForge
cd MadarForge
makepkg -si
```

The `PKGBUILD` at the repository root:

- builds with `cargo build --release --locked --workspace` (hence `Cargo.lock` is
  committed),
- depends on `avr-gcc`, `avr-libc`, `avrdude`, `simavr`,
- lists `avr-gdb` and `gtkwave` as optional dependencies,
- installs the binary, license files, documentation and the udev rules **without
  enabling them**.

`packaging/arch/PKGBUILD` is the AUR-ready copy, and
`packaging/arch/validate.sh` performs a structural check without a network or full
build — this is what the Arch CI job runs inside an `archlinux` container.

To make USB programmers usable without root, opt in explicitly:

```bash
sudo install -m644 /usr/lib/udev/rules.d/60-madarforge-programmers.rules \
  /etc/udev/rules.d/
sudo usermod -aG plugdev "$USER"     # log out and back in
sudo udevadm control --reload-rules && sudo udevadm trigger
```

The package installs the file to `/usr/lib/udev/rules.d/`; copying it into
`/etc/udev/rules.d/` is the deliberate action that activates it.

## From source

```bash
# Debian/Ubuntu toolchain
sudo apt-get install gcc-avr avr-libc avrdude simavr

cargo build --release --workspace
./target/release/madarforge doctor
```

Verify the environment before anything else:

```bash
madarforge doctor      # per-tool status: Ready / NotExecutable / Missing
madarforge devices     # verified device profiles
madarforge templates   # templates available for your device
```

## Requirements that are genuinely required

| Need | Why |
|---|---|
| Rust ≥ 1.80 | workspace MSRV; enforced by clippy's `incompatible_msrv` |
| `avr-gcc` + `avr-libc` | without them nothing can be built |
| `simavr` | simulation; 2.x for pin tracing, 1.6 for UART only |
| `avrdude` | only if you program hardware |

`simavr` 1.6 (Debian 12, Ubuntu 22.04) lacks `--add-trace`. MadarForge runs
anyway and reports `pin tracing: unavailable`. Arch ships a newer simavr with
tracing.

## Verifying the installation

```bash
madarforge devices                     # lists ATmega328P as verified
madarforge new demo --device atmega328p --template blink
madarforge build demo                  # writes demo/build/demo.elf and .hex
madarforge schematic-demo demo/schematics/blink.json
madarforge erc demo/schematics/blink.json        # expect: 0 findings
madarforge simulate demo/schematics/blink.json --seconds 3
```

Every step above is exercised by `scripts/e2e-acceptance.sh` in CI.

## Uninstalling

```bash
sudo pacman -Rns madarforge
```

The udev file is removed with the package. If you copied it to
`/etc/udev/rules.d/`, remove it there as well.

## Not covered

- **Flatpak, Snap, AppImage, Windows, macOS.** Linux-first by design; no packaging
  effort is spent elsewhere yet.
- **AUR submission.** The PKGBUILD is prepared and validated structurally, but it
  has not been published to the AUR, and this document does not claim it is
  installable with `yay -S madarforge`.
