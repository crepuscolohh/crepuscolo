#!/usr/bin/env bash
# Builds everything Crepuscolo offers for Linux, into dist/:
#   - crepuscolo_<version>_amd64.deb                Debian, Ubuntu, Zorin, Mint
#   - crepuscolo-<version>-linux-x86_64.tar.gz      any distribution
#   - CrepuscoloSetup-<version>-linux-x86_64        installer with a window (or --silent)
# each with its .sha256, plus the bare programs crepuscolo and crepuscolo-uninstall.
set -euo pipefail

cd "$(dirname "$0")"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
setup="CrepuscoloSetup-${version}-linux-x86_64"

# Paths on the building PC (its home folder, where the code is) stay out of the
# programs: file names in panic messages start at "~" or "crepuscolo".
remap=(--config "build.rustflags=['--remap-path-prefix=$HOME=~','--remap-path-prefix=$PWD=crepuscolo']")
# (The same for C code built along the way, such as Opus.)
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$HOME=~"
export CXXFLAGS="${CXXFLAGS:-} -ffile-prefix-map=$HOME=~"

echo "==> [1/4] Building Crepuscolo, the uninstaller and the packer (release)..."
cargo build --locked --release "${remap[@]}" -p rustcord --bin crepuscolo
cargo build --locked --release "${remap[@]}" -p rustcord-setup --bin crepuscolo-uninstall --bin crepuscolo-pack

echo "==> [2/4] Compressing them for the installer..."
./target/release/crepuscolo-pack

echo "==> [3/4] Building ${setup} (release)..."
cargo build --locked --release "${remap[@]}" -p rustcord-setup --bin crepuscolo-setup

echo "==> [4/4] Assembling dist/..."
mkdir -p dist
install -m 755 target/release/crepuscolo dist/crepuscolo
install -m 755 target/release/crepuscolo-uninstall dist/crepuscolo-uninstall
install -m 755 target/release/crepuscolo-setup "dist/$setup"
(cd dist && sha256sum "$setup" > "$setup.sha256")

sh packaging/linux/package.sh

echo ""
echo "Build complete! Outputs in dist/:"
ls -lh dist/
