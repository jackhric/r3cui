#!/bin/sh
# What CI checks, run locally: every crate's tests (the Kodi and Home Assistant clients against their in-process fakes,
# the drivers, the Integrations screens) and clippy with warnings as errors, for the desktop build and the device
# build (its evdev input and KMS display code; CI's Device package job also cross-compiles it, on main and for releases). Extra arguments go
# to `cargo test`, e.g. `scripts/test.sh -p kodi`. The translation files must hold every string on screen.
set -eu
cd "$(dirname "$0")/.."
python3 scripts/i18n.py --check
cargo test --workspace --locked "$@"
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy -p r3cui --no-default-features --features device --locked -- -D warnings
