# Maintainer: MadarForge contributors <maintainers@madarforge.dev>
pkgname=madarforge
pkgver=0.1.0
pkgrel=1
pkgdesc="Open, clean-room AVR engineering workbench: editor, avr-gcc build, avrdude flashing, schematic + simavr simulation"
arch=('x86_64' 'aarch64')
url="https://github.com/aghorbani84/MadarForge"
license=('GPL-3.0-or-later')
depends=('gcc-libs' 'glibc' 'avr-gcc' 'avr-libc' 'avrdude' 'simavr')
makedepends=('cargo' 'rust' 'git')
optdepends=(
  'avr-gdb: hardware debugging support'
  'gtkwave: view waveform dumps outside MadarForge'
)
source=("$pkgname-$pkgver.tar.gz::$url/archive/refs/tags/v$pkgver.tar.gz")
sha256sums=('SKIP')
options=(!lto)

build() {
  cd "$pkgname-$pkgver"
  export CARGO_TARGET_DIR=target
  cargo build --release --locked --workspace
}

check() {
  cd "$pkgname-$pkgver"
  export CARGO_TARGET_DIR=target
  cargo test --release --workspace --offline || return 1
}

package() {
  cd "$pkgname-$pkgver"
  install -Dm755 target/release/madarforge "$pkgdir/usr/bin/madarforge"
  install -Dm644 LICENSE "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
  install -Dm644 LICENSE-MIT "$pkgdir/usr/share/licenses/$pkgname/LICENSE-MIT"
  install -Dm644 README.md "$pkgdir/usr/share/doc/$pkgname/README.md"
  install -Dm644 docs/ARCHITECTURE.md "$pkgdir/usr/share/doc/$pkgname/ARCHITECTURE.md"
  install -Dm644 docs/AVR.md "$pkgdir/usr/share/doc/$pkgname/AVR.md"
  install -Dm644 docs/SCHEMATIC.md "$pkgdir/usr/share/doc/$pkgname/SCHEMATIC.md"
  install -Dm644 docs/SIMULATION.md "$pkgdir/usr/share/doc/$pkgname/SIMULATION.md"
  install -Dm644 docs/HARDWARE_PROGRAMMING.md "$pkgdir/usr/share/doc/$pkgname/HARDWARE_PROGRAMMING.md"
  install -Dm644 docs/THREAT_MODEL.md "$pkgdir/usr/share/doc/$pkgname/THREAT_MODEL.md"
  install -Dm644 docs/THIRD_PARTY.md "$pkgdir/usr/share/doc/$pkgname/THIRD_PARTY.md"
  # udev rules for common programmers (installed but not enabled automatically)
  install -Dm644 packaging/udev/60-madarforge-programmers.rules \
    "$pkgdir/usr/lib/udev/rules.d/60-madarforge-programmers.rules"
}
