#!/usr/bin/env bash
# Builds a release binary for one target, checks that it runs and packs it into dist/.
# Usage: scripts/package.sh x86_64-unknown-linux-musl
set -euo pipefail

target=$1
cd "$(dirname "$0")/.."
root=$PWD
cargo build --release --locked --target "$target"

exe=tadash
[[ $target == *windows* ]] && exe=tadash.exe
bin=${CARGO_TARGET_DIR:-target}/$target/release/$exe

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
XDG_DATA_HOME="$stage/data" "$bin" --version
XDG_DATA_HOME="$stage/data" "$bin" stats

mkdir "$stage/pkg"
cp "$bin" LICENSE README.md "$stage/pkg/"

# The binary contains the dependencies, and their licenses ask for these notices.
cargo metadata --format-version 1 --locked --filter-platform "$target" |
  jq -r '.packages[] | select(.source) | [.name, .version, .license // "see below", .manifest_path] | @tsv' |
  tr -d '\r' |
  while IFS=$'\t' read -r name version license manifest; do
    printf '\n======== %s %s (%s)\n\n' "$name" "$version" "$license"
    dir=$(dirname "$(printf '%s' "$manifest" | sed 's|\\\\*|/|g')")
    find "$dir" -maxdepth 1 -type f \( -iname 'licen[sc]e*' -o -iname 'copying*' -o -iname 'notice*' \) -exec cat {} +
  done > "$stage/pkg/THIRD-PARTY-LICENSES.txt"

mkdir -p dist
cd "$stage/pkg"
if [[ $target == *windows* ]]; then
  7z a -bso0 "$root/dist/tadash-$target.zip" ./*
else
  tar -czf "$root/dist/tadash-$target.tar.gz" -- *
fi
ls -l "$root/dist"
