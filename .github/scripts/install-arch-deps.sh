#!/usr/bin/env bash
# Prepare an Arch Linux container for makepkg. Containers cannot install the
# Landlock ruleset pacman 7 uses by default, so disable its download sandbox.
set -euo pipefail
sed -i '/^\[options\]/a DisableSandbox' /etc/pacman.conf
pacman -Syu --noconfirm
pacman -S --noconfirm --needed base-devel rust cargo gcc git shadow
