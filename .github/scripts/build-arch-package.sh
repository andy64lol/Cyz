#!/usr/bin/env bash
# Build the Arch package from a clean source tarball, as an unprivileged user.
set -euo pipefail
pkgver=$(sed -n 's/^pkgver=//p' PKGBUILD)
mkdir -p "/tmp/cyz-src/cyz-${pkgver}"
cp -a . "/tmp/cyz-src/cyz-${pkgver}/"
(cd /tmp/cyz-src && tar czf "cyz-${pkgver}.tar.gz" "cyz-${pkgver}")
cp "/tmp/cyz-src/cyz-${pkgver}.tar.gz" .
useradd -m builder || true
chown -R builder:builder .
su builder -c "cd \"$GITHUB_WORKSPACE\" && makepkg -s --noconfirm"
