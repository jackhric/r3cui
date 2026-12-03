# Dev loop (desktop, no device)

`scripts/test.sh` is what CI runs. To see the app with nothing set up, `cargo run -p r3cui -- --demo` (see
"The demo" below). The rest of this page is for running against the simulator and the fakes.

## 1. Run the core simulator (the remote's own state)

Clone Unfolded Circle's dockerized core next to this repo (or anywhere, and set `SIM_DIR`):

```sh
git clone https://github.com/unfoldedcircle/core-simulator ../core-simulator
scripts/sim.sh up        # also: seed | down | logs | env
```

`sim.sh up` starts the core plus its Home Assistant demo integration (`integration-hass` + a demo
HA), then configures all of that integration's entities in the core. r3cui doesn't read those entities
(its drivers talk to Home Assistant and Kodi directly), so they only matter if you open the simulator's
own configurator. What the UI takes from the simulator is the remote's state: power mode, battery,
Wi-Fi, display and sound settings.

The core listens on **`127.0.0.1:8090`** (override with `SIM_PORT`), not upstream's 8080, which is
commonly taken on a workstation (Steam's CEF debug port sits there). `scripts/sim.override.yml`
does the remap, binds everything to localhost and drops the demo HA's `privileged` flag.

The UI token is written to `core-simulator/docker/ui-env/ws-token`; `UC_MODEL` defaults to `UCR3`.
A WS test console is at `http://localhost:8090/ws.html`, the configurator at `/configurator`.
REST demo accounts: `admin`/`remote2`, `web-configurator`/`1234`.

## 2. Run our UI against it

```sh
eval "$(scripts/sim.sh env)"   # UC_SOCKET_URL + UC_TOKEN_PATH
export RUST_LOG=info           # remote_ui=debug dumps every entity and event
cargo run -p r3cui
```

A 480×800 window opens and authenticates with the core. The rest of the screen is filled by the drivers set up in
`config/modules.json` (Settings → Integrations; see below). It reconnects to the core every 2 s if the core goes away.
(`UC_TOKEN=<raw token>` also works instead of `UC_TOKEN_PATH`.)

## Notes / limits

- The simulator can't install custom UIs and has no suspend/BT/mic; it's for the WS + UI loop only.
- Device demo: `R3CUI_FEATURES=demo scripts/build-device.sh` compiles the demo in, and `UC_DEMO=1` in `settings.json`'s
  `env` turns it on, to try made-up devices and voice on the real remote.
- Device build: `scripts/build-device.sh` cross-compiles the `device` feature for aarch64 in a container and runs
  `packaging/pack.sh`; `scripts/test.sh` also clippy-checks that build. See docs/plan.md and docs/device-contract.md.
- r3cui bridge: `scripts/build-bridge.sh` builds it as a static aarch64 musl binary in the same container and runs
  `packaging/bridge.sh`, writing `packaging/out/bridge/r3cui-bridge.tar.gz`. See docs/voice.md.

## Simulating the hard keys

Physical buttons never come over the WebSocket, so the simulator can't inject them. On the desktop
the keyboard stands in (`Button::from_key` in `crates/r3cui/buttons/src/lib.rs`); the footer line shows what each press resolved to.

| Key | Button | Key | Button |
|---|---|---|---|
| arrows / Enter | d-pad / OK | `+` `-` `0` | volume up / down / mute |
| Backspace, Esc | BACK | Space `,` `.` | play / prev / next |
| `H` `M` | HOME, MENU | `S` `R` | stop, record |
| PgUp / PgDn | channel up / down | `1` `2` `3` | red, green, yellow (Remote Two) |

Volume and mute go to global control; Home and the input key (`V`) are the remote's own; everything else goes to
the current input's remote slot. What fills those is `config/modules.json` (see docs/drivers.md); on the first run
it is filled from the old `kodi` and `hidden_sources` keys of `config/settings.json`, if any.

## Stand-ins for Kodi and Home Assistant

The drivers can run against in-process fakes, so the whole UI works with no Kodi or Home Assistant at hand:

```sh
cargo run -p kodi --features testing --example fake-kodi -- 127.0.0.1:9095          # six films, d-pad walks them
cargo run -p homeassistant --features testing --example fake-ha -- 127.0.0.1:8124 t # a receiver with inputs, token t
```

Then add each in Settings → Integrations (Kodi: host `127.0.0.1` and the port as its WebSocket port; Home Assistant:
`http://127.0.0.1:8124` and the token).

The simulator's own demo Home Assistant (`127.0.0.1:8123`, token `HASS_TOKEN` in the simulator's `docker/.env`) has
a `media_player.receiver` that works as global control too.

## A stand-in Android TV

```sh
cargo run -p androidtv --features testing --example fake-androidtv   # 127.0.0.1:6466 and :6467, Cast on :8009; prints each pairing code
```

In Settings → Integrations choose Add integration → Android TV, set Address to `127.0.0.1`: pairing starts at once,
the keyboard opens, and the fake prints `pairing code: XXXXXX`. Type that code and press Pair (a wrong one stays on the
keyboard with an error). Then give the driver to an input's Remote and Screen slots (Inputs → Add input makes one when there is no source) and, if you like, to Power under Global control. The screen shows the film the fake's Cast receiver says is playing (a second argument after the Cast port is an address for its poster), over the app the fake reports.

`scripts/androidtv-interop.sh` checks the fake's Cast receiver against pychromecast.

The code depends on the client certificate, so a steps file cannot hold it: write it to a file as the fake prints it
and use `type-file <path>` in the steps, which types the file's text when the step comes.

## A stand-in Apple TV

```sh
cargo run -p appletv --features testing --example fake-appletv   # 127.0.0.1:49153; prints each pairing code and press
```

In Settings → Integrations choose Add integration → Apple TV and set Address to `127.0.0.1:49153` (a real box is
asked for its port; the fake is not): pairing starts at once and the fake prints `pairing code: NNNN`. Type it and
press Pair; after a wrong one the fake prints a new code. Then give the driver to an input's Remote slot and, if you
like, to Power under Global control. The code is random, so in a steps file use `type-file <path>` as for Android TV.

`scripts/appletv-interop.sh` checks the client and the fake against pyatv (`docs/appletv-client.md`).

## The demo

`cargo run -p r3cui -- --demo` (or `UC_DEMO=1`, or `--record` without `--live`) runs the real session with nothing
to connect to: an in-memory setup (`app::demo::integration::modules()`) puts the Demo driver behind global volume and source
and every input's remote, and behind Kodi's screen, and a made-up remote stands in for the core (battery, Wi-Fi to
join; keys `c` charger, `z` asleep, `x` every driver down). Nothing is written to `config/`. All the made-up values
are in `crates/r3cui/remote-ui/src/app/demo/data.rs`; the `--shots` stills read the same ones. `R3CUI_LANGUAGE=de_DE` starts it in
another language, as the remote's own setting would: take the tour in it to see that the longer words still fit.

## Driving the live app

`--steps <file> --out <dir>` plays a file of r3cui's command language through the window and takes pictures along the way
(`crates/r3cui/remote-ui/src/preview/steps.rs` plays it; the commands are `crates/r3cui/remote-ui/src/command/`, and `r3ctl help` lists them): the same lines
that `r3ctl` sends over the network (docs/configurator.md), with `snap <name>`, `type-file <path>` and `quit` for files
only. `key ok` taps a hard key, `kbtap Done` an on-screen keyboard key, `page <name>` opens a page by name (the names `--page <name>`
takes), `awake` puts away the charger card the simulator always shows. A line finishes before the next begins.
`scripts/tour.steps` visits every page and overlay (92 pictures): run it before and after a change to the Slint files
and compare the pictures to see that nothing moved:

```sh
cargo run -p r3cui -- --demo --steps scripts/tour.steps --out <dir>
```

`--model ucr2` runs any of these as a Remote Two: its taller screen, its tour text and its haptics.

`scripts/onboarding.steps` walks the first-run tour: every page, then each key held on the Remote's small screen
(`--onboarding` opens the tour in the demo, and anywhere else to see it again; it films with `--record` like the others). See docs/onboarding.md.
`scripts/voice.steps` holds the voice key in the demo (listening, thinking, the made-up answer) and taps it
(the input list).
`scripts/holds.steps` holds the demo's two keys with an action (Play, Record) and snaps the ring, then a tap of one, then a hold in
Settings, where a hold runs nothing (`Nav.holds-in-settings` in `ui/globals/nav.slint` turns that on).
`scripts/system.steps` walks the System pages in the demo (Menu, System, Update r3cui and its install, Firmware and its install,
Web configurator, Uninstall mid-hold); it also films with `--record <file.mp4> --frame <remote photo> --script steps:scripts/system.steps`.
The demo's firmware 2.8.4 → 2.9.0 and r3cui 0.1.0 → 0.2.0 updates, their made-up installs and Unfolded Circle's web configurator PINs are in
`crates/r3cui/remote-ui/src/app/demo/data.rs`; the demo never touches the network or the REST API. Outside the demo, `UC_RELEASES_URL` points
the r3cui update check at a stand-in for GitHub's `releases/latest`.

Other preview flags (the default desktop build has the `preview` feature): `--shots <dir>` saves a still per screen
from the demo data, `--snap <png>` one picture of the running window, `--press <key>` a key before `--snap`,
`--record <file.mp4> --frame <remote photo>` films a session (the demo, or the real one with `--live`;
`--script steps:<file>` films a steps file).

`--boot` shows the boot logo (the `boot` command plays it again). On the remote it shows by itself at the first launch after the remote turns on (when
it turned on, from the clocks, differs from what `last-boot` in the data folder holds), not when only the UI restarts.

## Hot reload

`scripts/dev.sh` runs the UI against the simulator with Slint live preview
(`SLINT_LIVE_PREVIEW=1` + `--features slint/live-preview`): saving any `.slint` file under `crates/r3cui/ui/` reloads
the running window. Rust edits need a restart; with `watchexec` installed the script does that too.

## A real Kodi

Kodi is a driver: add it in Settings → Integrations with its host and ports. Kodi needs "Allow remote control via HTTP"
and remote control from other systems enabled (HTTP 8080, WebSocket 9090 by default).

`scripts/sim.sh kodi` starts the community Kodi *core integration* (`albator78/kodi-integration`) in the simulator and
registers it with the core. r3cui doesn't use it; it is only there to try the simulator's own configurator.
