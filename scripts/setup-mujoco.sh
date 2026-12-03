#!/usr/bin/env bash
# Download and verify the MuJoCo C library used by crates/novaloop-mujoco.
# Usage: scripts/setup-mujoco.sh [install_dir]   (default: ./.mujoco)
# Prints the environment variables to export. Linux x86_64 only.
set -euo pipefail

VERSION="3.17.0"
SHA256="b3246fc698ca27e05ce36047fe2b6866fe23c9e95a26b3a84dd48f011b85e3e4"
URL="https://github.com/google-deepmind/mujoco/releases/download/${VERSION}/mujoco-${VERSION}-linux-x86_64.tar.gz"
DIR="$(realpath -m "${1:-.mujoco}")"

mkdir -p "$DIR"
if [ ! -d "$DIR/mujoco-${VERSION}/lib" ]; then
  tmp="$(mktemp)"
  curl -fsSL ${CA_BUNDLE:+--cacert "$CA_BUNDLE"} -o "$tmp" "$URL"
  echo "${SHA256}  ${tmp}" | sha256sum -c - >&2
  tar -xzf "$tmp" -C "$DIR"
  rm -f "$tmp"
fi
echo "export MUJOCO_DYNAMIC_LINK_DIR=\"$DIR/mujoco-${VERSION}/lib\""
echo "export LD_LIBRARY_PATH=\"$DIR/mujoco-${VERSION}/lib\${LD_LIBRARY_PATH:+:\$LD_LIBRARY_PATH}\""
