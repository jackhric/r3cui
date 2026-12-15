#!/usr/bin/env bash
# Checks the Cast receiver that crates/integrations/androidtv's FakeTv plays against pychromecast, the reference Cast sender:
# pychromecast's client reads what the fake says is playing and seeks it. The crate's own Cast client is then tested
# against that same fake. Not part of CI: it downloads pychromecast. Needs uv. See docs/androidtv-client.md.
set -euo pipefail

PYCHROMECAST=14.1.1

root=$(cd "$(dirname "$0")/.." && pwd)
work=${ANDROIDTV_INTEROP_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/r3cui-androidtv-interop/$PYCHROMECAST}
if [ ! -x "$work/venv/bin/python" ]; then
    mkdir -p "$work"
    uv venv --quiet "$work/venv"
    uv pip install --quiet --python "$work/venv/bin/python" "PyChromecast==$PYCHROMECAST"
fi

cd "$root"
cargo build --quiet -p androidtv --features testing --examples
examples=${CARGO_TARGET_DIR:-$root/target}/debug/examples

echo "pychromecast's client, our fake Cast receiver:"
"$work/venv/bin/python" crates/integrations/androidtv/interop/their_client.py "$examples/fake-androidtv"
