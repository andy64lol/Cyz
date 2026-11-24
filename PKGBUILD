# Maintainer: Andy <andy64lolxd@gmail.com>
pkgname=cyz
pkgver=0.0.1
pkgrel=1
pkgdesc="Cyz compiler (.cyz to C via cc)"
arch=('x86_64' 'aarch64')
url="https://github.com/andy64lol/Cyz"
license=('MIT')
depends=('gcc' 'zlib' 'openssl' 'sqlite' 'ncurses')
makedepends=('rust' 'cargo')
source=("$pkgname-$pkgver.tar.gz")
sha256sums=('SKIP')

build() {
    cd "$pkgname-$pkgver"
    cargo build --release --locked
}

package() {
    cd "$pkgname-$pkgver"
    install -Dm755 "target/release/$pkgname" "$pkgdir/usr/bin/$pkgname"
}
EOF
echo done