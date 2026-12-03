#!/usr/bin/env bash
# Checks crates/integrations/appletv against pyatv, the reference implementation of the Apple TV's Companion protocol, both ways:
# our client with pyatv's fake Apple TV, and pyatv's client with our FakeAppleTv. Not part of CI: it downloads pyatv.
# Needs git and uv. See docs/appletv-client.md.
set -euo pipefail

# The release the crate was written against, and the SRP library version that release pins.
PYATV=v0.18.0
SRPTOOLS=1.0.1

root=$(cd "$(dirname "$0")/.." && pwd)
work=${APPLETV_INTEROP_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/r3cui-appletv-interop/$PYATV}
if [ ! -d "$work/pyatv" ]; then
    mkdir -p "$work"
    git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$PYATV" https://github.com/postlund/pyatv.git "$work/pyatv"
fi
if [ ! -x "$work/venv/bin/python" ]; then
    uv venv --quiet "$work/venv"
    uv pip install --quiet --python "$work/venv/bin/python" "$work/pyatv" "srptools==$SRPTOOLS"
fi

cd "$root"
cargo build --quiet -p appletv --features testing --examples
examples=${CARGO_TARGET_DIR:-$root/target}/debug/examples

echo "our client, pyatv's fake Apple TV:"
"$work/venv/bin/python" crates/integrations/appletv/interop/our_client.py "$work/pyatv" "$examples/appletv-pair" "$examples/appletv-watch"
echo "pyatv's client, our fake Apple TV:"
"$work/venv/bin/python" crates/integrations/appletv/interop/their_client.py "$examples/fake-appletv"
