#!/usr/bin/env bash
# Builds the web app on Vercel: installs Rust and Trunk, then writes apps/planwright-web/dist.
set -euo pipefail
if ! command -v cargo >/dev/null; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
fi
source "$HOME/.cargo/env"
rustup target add wasm32-unknown-unknown
TRUNK_VERSION=0.22.3
if ! command -v trunk >/dev/null; then
  curl -sSL "https://github.com/trunk-rs/trunk/releases/download/v${TRUNK_VERSION}/trunk-x86_64-unknown-linux-gnu.tar.gz" \
    | tar xz -C "$HOME/.cargo/bin"
fi
cd apps/planwright-web
trunk build --release
