#!/usr/bin/env bash
# Builds the web app on Vercel: installs Rust and Trunk, then writes apps/planwright-web/dist.
set -euo pipefail
# Vercel's image may carry a cargo without rustup; install rustup so the wasm target can be added.
if ! command -v rustup >/dev/null; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --no-modify-path
fi
export PATH="$HOME/.cargo/bin:$PATH"
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"
rustup default stable
rustup target add wasm32-unknown-unknown
TRUNK_VERSION=0.22.3
# Vercel's build image has an older glibc than the prebuilt gnu Trunk needs: use the static musl
# build, and compile Trunk only if that download is unavailable.
mkdir -p "$HOME/.local/bin"
export PATH="$HOME/.local/bin:$PATH"
if ! trunk --version >/dev/null 2>&1; then
  rm -f "$HOME/.local/bin/trunk"
  curl -fsSL "https://github.com/trunk-rs/trunk/releases/download/v${TRUNK_VERSION}/trunk-x86_64-unknown-linux-musl.tar.gz" \
    | tar xz -C "$HOME/.local/bin" || true
  trunk --version >/dev/null 2>&1 || cargo install trunk --locked --version "${TRUNK_VERSION}" --root "$HOME/.local"
fi
trunk --version
cd apps/planwright-web
trunk build --release
