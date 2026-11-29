#!/usr/bin/env bash
# Publish a Cyz release's Arch packages into andy-repo.
set -euo pipefail
tag="${TAG}"
version="${tag#v}"
cd andy-repo
git config user.name 'github-actions[bot]'
git config user.email '41898282+github-actions[bot]@users.noreply.github.com'
git remote set-url origin "https://x-access-token:${ANDY_REPO_TOKEN}@github.com/andy64lol/andy-repo.git"
shopt -s nullglob
cyz_archives=(../assets/cyz-${version}-*-x86_64.pkg.tar.* ../assets/cyz-${version}-*-aarch64.pkg.tar.*)
debug_archives=(../assets/cyz-debug-${version}-*-x86_64.pkg.tar.*)
if ((${#cyz_archives[@]} == 0)); then
  echo "No cyz package archives found in the release" >&2
  exit 1
fi
bash scripts/publish.sh "${cyz_archives[@]}"
if ((${#debug_archives[@]} > 0)); then
  bash scripts/publish.sh "${debug_archives[@]}"
fi
echo "Published cyz $version to andy-repo; its CI rebuilds the pacman databases." >> "$GITHUB_STEP_SUMMARY"
