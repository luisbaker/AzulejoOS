# SPDX-License-Identifier: MIT
# Built on the phone, from a checkout:  makepkg -si
pkgname=azulejo
pkgver=0.1.0
pkgrel=1
pkgdesc="A live-tile phone interface, its apps and an app SDK, on top of Omamobile"
arch=(any)
url="https://github.com/luisbaker/AzulejoOS"
license=(MIT Apache-2.0)
depends=(omamobile-shell python pyside6 python-dbus ttf-opensans)
optdepends=('omatel-agent: calls and texts')
install=azulejo.install

package() {
  "$startdir/install" "$pkgdir"
}
