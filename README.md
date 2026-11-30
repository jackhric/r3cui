<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/logo.svg">
    <img alt="r3cui" src="docs/images/logo.svg" width="320">
  </picture>
</p>

<p align="center">
  A simplified <a href="https://www.unfoldedcircle.com/">Unfolded Circle Remote 3</a> interface for your big ass home theater setup
</p>

<p align="center">
  <a href="https://www.unfoldedcircle.com/"><img alt="Unfolded Circle Remote 3" src="https://img.shields.io/badge/Unfolded%20Circle-Remote%203-000000?logo=data:image/svg%2bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjIyIDIyIDIxMiAyMTIiPjxwYXRoIGZpbGw9IiNmZmYiIGQ9Ik0yMiAxMjhoMTQyYTcxIDcxIDAgMCAxLTE0MiAwek0yMzQgNTd2MTQyYTcxIDcxIDAgMCAxIDAtMTQyeiIvPjwvc3ZnPgo="></a>
  <a href="LICENSE"><img alt="License: GPL-3.0" src="https://img.shields.io/badge/License-GPL--3.0-blue"></a>
  <a href="https://github.com/jackhric/r3cui/releases"><img alt="Release" src="https://img.shields.io/github/v/release/jackhric/r3cui?include_prereleases&sort=semver&label=Release&color=E8343A"></a>
  <img alt="Status: beta" src="https://img.shields.io/badge/Status-beta-orange">
  <a href="https://www.rust-lang.org"><img alt="Rust" src="https://img.shields.io/badge/Rust-B7410E?logo=rust&logoColor=white"></a>
  <a href="https://slint.rs"><img alt="Slint" src="https://img.shields.io/badge/Slint-2379F4?logo=slint&logoColor=white"></a>
</p>

<p align="center">
  <a href="#how-it-works">How it works</a> ·
  <a href="#install">Install</a> ·
  <a href="https://jackhric.github.io/r3cui/docs/guide/how-it-works/">User guide</a> ·
  <a href="https://jackhric.github.io/r3cui/docs/develop/">Developer guide</a>
</p>

<p align="center">
  <a href="docs/images/screenshots/now-playing.png"><img alt="Now playing: the movie poster, time and controls" src="docs/images/screenshots/now-playing.png" width="19%"></a>
  <a href="docs/images/screenshots/poster-wall.png"><img alt="Movie library: a wall of posters" src="docs/images/screenshots/poster-wall.png" width="19%"></a>
  <a href="docs/images/screenshots/inputs.png"><img alt="Pick an input on the receiver" src="docs/images/screenshots/inputs.png" width="19%"></a>
  <a href="docs/images/screenshots/volume.png"><img alt="Volume, with the keys lit blue for the PlayStation input" src="docs/images/screenshots/volume.png" width="19%"></a>
  <a href="docs/images/screenshots/home.png"><img alt="Home, with the red lava background for Kodi" src="docs/images/screenshots/home.png" width="19%"></a>
</p>

## What it is

r3cui replaces the touchscreen UI on the Remote 3 with a simple, single-purpose remote for a home theater.

- **Kodi on the remote**: what is playing, your library as a wall of posters, audio tracks and subtitles by name
- **One volume everywhere**: the volume keys and the touch strip control your receiver from any screen
- **Inputs with a hold**: hold Home, pick an input, and your receiver switches
- **Key lights that match** the input you are on or the poster that is playing
- **Voice**: hold the voice key and talk to Home Assistant
- **Set up on the remote or from a browser**, with no code

> [!WARNING]
> **Installing r3cui voids your Remote 3 warranty.** The remote keeps a permanent record that a custom UI was
> installed. That record stays even if you go back to the original UI. This is beta software: things may break, and
> things are 100% bound to change.

## How it works

r3cui has three ideas. The [user guide](https://jackhric.github.io/r3cui/docs/guide/how-it-works/) explains each one.

**1. Integrations.** r3cui talks to your devices itself, over Wi-Fi. Today it has Home Assistant, Kodi and Android TV.
It does not use the integrations set up in Unfolded Circle's own software.

```mermaid
flowchart LR
  R["<b>Remote 3</b><br>running r3cui"]
  R -- Wi-Fi --> HA["<b>Home Assistant</b><br>integration"] --> RX["<b>Receiver, TV</b><br>volume, inputs, power"]
  R -- Wi-Fi --> K["<b>Kodi</b><br>integration"] --> KB["<b>Kodi</b><br>playback and library"]
  R -- Wi-Fi --> A["<b>Android TV</b><br>integration"] --> AB["<b>Android TV box</b><br>keys, the app in front, power"]
```

**2. Global control.** Volume, inputs, power and voice work the same on every screen. You point them at the device
that runs your room, usually a receiver or a TV.

```mermaid
flowchart LR
  V([Volume]) & I([Inputs]) & P([Power]) & T([Voice]) --> HA["<b>Home Assistant</b><br>your receiver or TV"]
```

<table>
  <tr>
    <td align="center" valign="top" width="25%"><img alt="Volume" src="docs/images/guide/r-volume.webp" width="170"><br><b>Volume</b><br><sub>The + and − keys, the touch strip, and mute.</sub></td>
    <td align="center" valign="top" width="25%"><img alt="Inputs" src="docs/images/guide/r-inputs.webp" width="170"><br><b>Inputs</b><br><sub>Hold Home, then pick one.</sub></td>
    <td align="center" valign="top" width="25%"><img alt="Power" src="docs/images/guide/r-power.webp" width="170"><br><b>Power</b><br><sub>Hold Power until the ring is full.</sub></td>
    <td align="center" valign="top" width="25%"><img alt="Voice" src="docs/images/guide/r-voice.webp" width="170"><br><b>Voice</b><br><sub>Hold the voice key and talk.</sub></td>
  </tr>
</table>

**3. Inputs.** Each input has its own keys and its own screen. Every other key follows the input you are on.

```mermaid
flowchart LR
    KODI["<b>KODI</b>"] -- keys --> K1[Kodi]
    KODI -- screen --> K2["Kodi<br>now playing, library"]
    ATV["<b>ANDROID TV</b>"] -- keys --> A1[Android TV]
    ATV -- screen --> A2["Android TV<br>the app in front"]
    PS["<b>PLAYSTATION 5</b>"] -. keys .-> N1[Nothing]
    PS -. screen .-> N2["Nothing<br>shows its icon"]
```

## The keys

<p align="center"><img alt="The keys of the Remote 3, numbered" src="docs/images/guide/keys.webp" width="300"></p>

| | Always the same | |
|---|---|---|
| 1 | **Touch strip** | Slide for volume. Double-tap to mute. |
| 2 | **Home** | Tap: the home screen. Hold: your inputs. |
| 3 | **Power** | Hold: turn your theater on or off. |
| 4 | **Volume + and −** | One step for each press. |
| 5 | **Mute** | Mute and unmute. |
| 6 | **Voice** | Hold and talk. Let go when you are done. |
| 7 | **Menu** | Hold: r3cui's menu. A tap goes to the input. |

| | Follow the input you are on | |
|---|---|---|
| 8 | **Back** | Back on the device. Also closes r3cui's pages. |
| 9 | **D-pad and OK** | Move and select on the device. |
| 10 | **Channel up and down** | Sent to the device. |
| 11 | **Record, previous, stop, play, next** | Sent to the device. |

## Install

### Requirements

- An [Unfolded Circle Remote 3](https://www.unfoldedcircle.com/) with firmware 2.8.4 or newer
- A computer on the same network as the remote
- Your remote's IP address and web configurator PIN. Both are in the remote's settings
- Something for r3cui to control. For the full experience: [Home Assistant](https://www.home-assistant.io) with your
  receiver or TV in it, and [Kodi](https://kodi.tv)

### Run the installer

On macOS or Linux, run this in a terminal and answer its questions:

```sh
curl -fsSLO https://github.com/jackhric/r3cui/releases/latest/download/install.sh && sh install.sh
```

On Windows, download [`install.bat`](https://github.com/jackhric/r3cui/releases/latest/download/install.bat) and
double-click it.

The script asks for your remote's IP address and PIN, shows the warranty warning, then downloads the latest release
and installs it. Wait for the remote to show the new screen. If it does not, restart the remote.

<details>
<summary>Install by hand instead</summary>

Download `r3cui-<version>.tar.gz` from the [Releases](https://github.com/jackhric/r3cui/releases) page, open a terminal in
the folder with the file and run this command. Put your PIN and IP address in place of `<PIN>` and `<IP>`.

```sh
curl -u 'web-configurator:<PIN>' \
  'http://<IP>/api/system/install/ui?void_warranty=yes' \
  --form 'file=@r3cui-<version>.tar.gz'
```

</details>

### Set it up

r3cui starts with a short tour of the keys. Then:

1. [Add your integrations](https://jackhric.github.io/r3cui/docs/guide/integrations/): hold Menu, Integrations, Manage integrations, Add integration.
2. [Set global control](https://jackhric.github.io/r3cui/docs/guide/global-control/): the device for volume, inputs and power.
3. [Give each input its keys and screen](https://jackhric.github.io/r3cui/docs/guide/inputs/).

<table>
  <tr>
    <td align="center" valign="top" width="25%"><img alt="Hold Menu" src="docs/images/guide/s-menu.webp" width="170"><br><b>1. Hold Menu</b><br><sub>Pick Integrations.</sub></td>
    <td align="center" valign="top" width="25%"><img alt="Manage integrations" src="docs/images/guide/s-integrations.webp" width="170"><br><b>2. Manage integrations</b><br><sub>The last row.</sub></td>
    <td align="center" valign="top" width="25%"><img alt="Add integration" src="docs/images/guide/s-add-integration.webp" width="170"><br><b>3. Add integration</b><br><sub>Pick the one you want.</sub></td>
    <td align="center" valign="top" width="25%"><img alt="Fill it in" src="docs/images/guide/s-kodi-setup.webp" width="170"><br><b>4. Fill it in</b><br><sub>Most need only an address.</sub></td>
  </tr>
</table>

Typing on a remote is slow. The [r3cui configurator](https://jackhric.github.io/r3cui/docs/guide/configurator/) does the same from a browser.

## Guides

| | |
|---|---|
| [How r3cui works](https://jackhric.github.io/r3cui/docs/guide/how-it-works/) | Integrations, global control and inputs, in pictures |
| [The keys](https://jackhric.github.io/r3cui/docs/guide/keys/) | What every key does |
| [Integrations](https://jackhric.github.io/r3cui/docs/guide/integrations/) | Home Assistant, Kodi and Android TV, and how to add them |
| [Global control](https://jackhric.github.io/r3cui/docs/guide/global-control/) | Volume, inputs, power and voice |
| [Inputs](https://jackhric.github.io/r3cui/docs/guide/inputs/) | Names, icons, colours and the two slots |
| [Hand-made inputs](https://jackhric.github.io/r3cui/docs/guide/hand-made-inputs/) | What they are and why we do not recommend them |
| [Voice and the r3cui bridge](https://jackhric.github.io/r3cui/docs/guide/voice/) | Talk to Home Assistant |
| [The r3cui configurator](https://jackhric.github.io/r3cui/docs/guide/configurator/) | Set up from a browser |
| [Developer guide](https://jackhric.github.io/r3cui/docs/develop/) | Run r3cui on your desktop and [write an integration](https://jackhric.github.io/r3cui/docs/develop/integrations/) |

## Go back to the original UI

Run `uninstall.sh` (macOS or Linux) or `uninstall.bat` (Windows), from the same
[release](https://github.com/jackhric/r3cui/releases/latest). It asks whether to switch back to the original UI, which
keeps r3cui installed, or to remove r3cui completely:

```sh
curl -fsSLO https://github.com/jackhric/r3cui/releases/latest/download/uninstall.sh && sh uninstall.sh
```

You can also do this on the remote: hold Menu, pick System, then Uninstall.

<details>
<summary>By hand</summary>

```sh
curl -u 'web-configurator:<PIN>' -X PUT 'http://<IP>/api/system/install/ui?enable=false'   # original UI
curl -u 'web-configurator:<PIN>' -X DELETE 'http://<IP>/api/system/install/ui'             # remove r3cui
```

</details>

If r3cui fails to start many times in a row, the remote goes back to the original UI by itself.

## Development

```sh
cargo run -p r3cui -- --demo     # the whole app in a window, on made-up data
scripts/test.sh                  # what CI runs
```

See the [developer guide](https://jackhric.github.io/r3cui/docs/develop/) and the design notes in [`docs/`](docs/).

## Credits

r3cui now has its own integrations, and stands on the shoulders of the existing Remote 3 ones:

- [Kodi integration](https://github.com/albaintor/integration-kodi) by [@albaintor](https://github.com/albaintor)
- [Home Assistant integration](https://github.com/unfoldedcircle/integration-home-assistant) by
  [@zehnm](https://github.com/zehnm) and [Unfolded Circle](https://github.com/unfoldedcircle)

## AI Disclaimer

This project was built with heavy use of [Claude Code](https://claude.com/claude-code).

## License

[GPL-3.0](LICENSE)

r3cui is not made by [Unfolded Circle](https://www.unfoldedcircle.com) and is not supported by them.
