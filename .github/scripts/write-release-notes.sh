#!/usr/bin/env bash
# Generate release notes from the commits in the tagged range.
set -euo pipefail
cd "${GITHUB_WORKSPACE}"
tag="${TAG}"
version="${tag#v}"
previous=$(git describe --tags --abbrev=0 "${tag}^" 2>/dev/null || true)
{
  echo "Cyz $version"
  echo
  if [ -n "$previous" ]; then
    echo "Changes since $previous:"
    git log --no-merges --pretty='- %s' "$previous..$tag"
  else
    echo "Initial tagged release."
    git log --no-merges --pretty='- %s' "$tag"
  fi
  echo
  echo "Packages: x86_64 and aarch64 Arch Linux archives. Detached debug symbols are x86_64 only."
} > notes.md
