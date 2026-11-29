#!/usr/bin/env bash
# Collect binaries, Arch packages, and checksums into assets/.
set -euo pipefail
cd "${GITHUB_WORKSPACE}"
mkdir -p assets
cp dist/cyz-bin-x86_64/cyz assets/cyz-x86_64
cp dist/cyz-bin-aarch64/cyz assets/cyz-aarch64
cp dist/cyz-arch-package-x86_64/*.pkg.tar.* assets/
cp dist/cyz-arch-package-aarch64/*.pkg.tar.* assets/
(cd assets && sha256sum * > SHA256SUMS)
ls -l assets
