#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
harness=$("$here/build.sh" | tail -n 1)
cargo build --release --quiet --manifest-path "$here/Cargo.toml"
exec "$here/../../target/release/lockstep" "$harness" "$1" "${2:-20000000}"
