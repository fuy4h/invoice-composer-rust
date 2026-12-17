#!/usr/bin/env bash
set -euo pipefail

echo "Cài đặt Rust toolchain cho Ubuntu..."
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source "$HOME/.cargo/env"
rustup target add wasm32-unknown-unknown
cargo install trunk --locked
echo "Hoàn tất! Chạy 'cd crates/invoice-web && trunk build --release && cd ../.. && cargo run --release -p invoice-server'"
