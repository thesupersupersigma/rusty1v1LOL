#!/usr/bin/env bash
# Makes data/original/ and ignored/assets/ from your own copy of the game: tools/gen-data.sh --help
# (crates/setup; Windows PowerShell: cargo run --release -p rusty1v1-setup -- --game <dir>)
exec cargo run -q --release --manifest-path "$(dirname "$0")/../Cargo.toml" -p rusty1v1-setup -- "$@"
