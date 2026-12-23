#!/bin/sh
# Everything that has to pass before a change goes in.
set -e
cd "$(dirname "$0")"
npm --prefix ui run build
npm --prefix ui test
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
