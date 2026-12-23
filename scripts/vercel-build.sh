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
if ! command -v trunk >/dev/null; then
  mkdir -p "$HOME/.local/bin"
  export PATH="$HOME/.local/bin:$PATH"
  curl -sSL "https://github.com/trunk-rs/trunk/releases/download/v${TRUNK_VERSION}/trunk-x86_64-unknown-linux-gnu.tar.gz" \
    | tar xz -C "$HOME/.local/bin"
fi
cd apps/planwright-web
trunk build --release
