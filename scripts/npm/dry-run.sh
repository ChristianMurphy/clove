#!/usr/bin/env bash
# Assembles the npm packages from a published release, packs them, installs
# the launcher and this machine's platform package into a temp prefix, and
# runs `clove --version` through it. Publishes nothing.
#   scripts/npm/dry-run.sh v0.1.32
set -euo pipefail
tag="${1:?usage: dry-run.sh <tag>}"
here="$(cd "$(dirname "$0")" && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"

gh release download "$tag" -R pierre-borckmans/clove -D assets -p 'clove-v*.tar.gz' -p checksums.txt
node "$here/assemble.mjs" "$tag" assets pkgs

mkdir tgz
for dir in pkgs/clove-* pkgs/clove; do
  echo "== $(node -p "require('./$dir/package.json').name")"
  (cd "$dir" && npm pack --dry-run 2>&1 | grep -E 'npm notice ([0-9.]+[kMG]?B |name:|version:|package size|unpacked size|total files)')
  (cd "$dir" && npm pack --silent --pack-destination "$tmp/tgz" >/dev/null)
done

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) native=darwin-arm64 target=aarch64-apple-darwin ;;
  Darwin-x86_64) native=darwin-x64 target=x86_64-apple-darwin ;;
  Linux-aarch64) native=linux-arm64 target=aarch64-unknown-linux-gnu ;;
  Linux-x86_64) native=linux-x64 target=x86_64-unknown-linux-gnu ;;
  *) echo "no clove build for $(uname -sm)" >&2; exit 1 ;;
esac
v="${tag#v}"
# --omit=optional: the other platform packages aren't on the registry yet.
npm install --global --prefix prefix --omit=optional --no-audit --no-fund --loglevel=error \
  "./tgz/pierre-borckmans-clove-$v.tgz" "./tgz/pierre-borckmans-clove-$native-$v.tgz"

echo "== installed"
got="$(prefix/bin/clove --version)"
echo "clove --version: $got"
[[ "$got" == *"$v"* ]] || { echo "expected $v" >&2; exit 1; }
installed="prefix/lib/node_modules/@pierre-borckmans/clove-$native/bin/clove"
tar -xzOf "assets/clove-$tag-$target.tar.gz" "clove-$tag-$target/clove" | cmp - "$installed"
echo "binary identical to the release tarball's"
if [[ "$native" == darwin-* ]]; then
  codesign --verify --strict "$installed"
  codesign -dvv "$installed" 2>&1 | grep -E '^(Authority=Developer ID|TeamIdentifier=)'
fi

echo "== launcher without its platform package"
rm -rf "prefix/lib/node_modules/@pierre-borckmans/clove-$native"
if prefix/bin/clove --version 2>err.txt; then
  echo "expected a failure" >&2
  exit 1
fi
cat err.txt
echo "dry run passed"
