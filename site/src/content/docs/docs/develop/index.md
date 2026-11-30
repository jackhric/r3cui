---
title: Build and run
description: Run r3cui on your desktop with made-up data, run the tests, and build it for the remote.
---

r3cui is written in Rust with [Slint](https://slint.rs). You do not need a remote to work on it: the whole app runs
in a window on your desktop.

## Run it

You need [Rust](https://rustup.rs). On Linux you also need the development packages for fontconfig, xkbcommon and
Wayland.

```sh
git clone https://github.com/jackhric/r3cui
cd r3cui
cargo run -p r3cui -- --demo
```

A 480×800 window opens with made-up devices: a receiver, a film playing and a library. Nothing is saved. Add
`--onboarding` to see the first-run tour.

Your keyboard stands in for the remote's keys:

| Keyboard | Remote | Keyboard | Remote |
|---|---|---|---|
| Arrows, Enter | D-pad, OK | `+` `-` `0` | Volume up, down, mute |
| Backspace, Esc | Back | Space `,` `.` | Play, previous, next |
| `H` `M` | Home, Menu | `S` `R` | Stop, record |
| PgUp, PgDn | Channel up, down | `V` | Voice |

## Where things are

| Path | What it is |
|---|---|
| `crates/sdk` | `r3cui-sdk`: what an integration is written against |
| `crates/kodi`, `crates/homeassistant`, `crates/androidtv` | The integrations, one crate each |
| `crates/r3cui` | The app. `src/` is Rust, `ui/` is Slint |
| `crates/bridge` | The r3cui bridge, for the microphone |
| `crates/r3ctl` | Remote control of r3cui from a computer |
| `docs/` | Design notes for each part |

The design notes go deeper than this guide:
[drivers](https://github.com/jackhric/r3cui/blob/main/docs/drivers.md), [conventions](https://github.com/jackhric/r3cui/blob/main/docs/conventions.md),
[the device contract](https://github.com/jackhric/r3cui/blob/main/docs/device-contract.md), [voice](https://github.com/jackhric/r3cui/blob/main/docs/voice.md) and
[the dev loop](https://github.com/jackhric/r3cui/blob/main/scripts/dev.md).

## Test

```sh
scripts/test.sh
```

This is what CI runs: every test in the workspace, then clippy with warnings as errors.

## Build for the remote

```sh
scripts/build-device.sh
```

This builds for the remote in a container and writes `packaging/out/r3cui-<version>.tar.gz`. Install that file
with the install script:

```sh
./install.sh <IP> <PIN> packaging/out/r3cui-<version>.tar.gz
```

:::danger[This voids your warranty]
The first install of any custom UI writes a permanent record on the remote. See
[Getting started](../getting-started/).
:::

## Next

- [Write an integration](integrations/)
- [Drive the remote](remote-control/)
