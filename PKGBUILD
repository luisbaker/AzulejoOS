# SPDX-License-Identifier: MIT
# Built on the phone, from a checkout:  makepkg -si
pkgname=azulejo
pkgver=0.2.0
pkgrel=1
pkgdesc="A live-tile phone interface, its apps and an app SDK, on top of Omamobile"
arch=(aarch64 x86_64)
url="https://github.com/luisbaker/AzulejoOS"
license=(MIT Apache-2.0)
depends=(omamobile-shell gcc-libs fontconfig libglvnd libxkbcommon wayland ttf-opensans)
makedepends=(rust)
optdepends=('omatel-agent: calls and texts')
# The C code of the bundled SQLite doesn't link with makepkg's own LTO.
options=(!lto)
install=azulejo.install

build() {
  cd "$startdir"
  CARGO_TARGET_DIR="$srcdir/target" cargo build --release --locked
}

package() {
  AZULEJO_BIN="$srcdir/target/release" "$startdir/install" "$pkgdir"
}
