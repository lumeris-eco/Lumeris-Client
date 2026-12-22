#!/bin/sh
# Every change must pass this. "./check.sh full" also unpacks every archive entry (about a minute).
set -e
cd "$(dirname "$0")"
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
if [ "$1" = full ]; then
    cargo test --release -p eco-assets -- --ignored
fi
