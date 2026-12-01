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
  <a href="#features">Features</a> ·
  <a href="#getting-started">Getting started</a> ·
  <a href="#go-back-to-the-original-ui">Uninstall</a>
</p>

<p align="center">
  <a href="docs/images/screenshots/now-playing.png"><img alt="Now playing: the movie poster, time and controls" src="docs/images/screenshots/now-playing.png" width="19%"></a>
  <a href="docs/images/screenshots/poster-wall.png"><img alt="Movie library: a wall of posters" src="docs/images/screenshots/poster-wall.png" width="19%"></a>
  <a href="docs/images/screenshots/inputs.png"><img alt="Pick an input on the receiver" src="docs/images/screenshots/inputs.png" width="19%"></a>
  <a href="docs/images/screenshots/volume.png"><img alt="Volume, with the keys lit blue for the PlayStation input" src="docs/images/screenshots/volume.png" width="19%"></a>
  <a href="docs/images/screenshots/home.png"><img alt="Home, with the red lava background for Kodi" src="docs/images/screenshots/home.png" width="19%"></a>
</p>

## Features

- Deep [Kodi](https://kodi.tv) integration: now playing, your library as a wall of posters, audio tracks and subtitles
- Easy input switching for receivers and TVs: hold Home and pick one
- Global volume, power and voice controls from any screen
- Reactive and dynamic button backlighting depending on input, currently playing media, etc.
- Can update on the remote itself from the System menu
- Focuses on simplicity and single purpose

## Beta software

This is beta software. Things may break, and things are 100% bound to change.

r3cui works closely with [Kodi](https://kodi.tv) and [Home Assistant](https://www.home-assistant.io).

## Warranty

These be treacherous waters. Ye be warned!

**Installing r3cui voids your Remote 3 warranty.** The remote keeps a permanent record that a custom
screen was installed. That record stays even if you go back to the original UI.

## Getting started

### Requirements

- An [Unfolded Circle Remote 3](https://www.unfoldedcircle.com/) with firmware 2.8.4 or
  newer
- A computer on the same network as the remote
- Your remote's IP address and web configurator PIN. You can find both in Unfolded Circle's UI settings

### Install

Open the [web installer](https://jackhric.github.io/r3cui/install/) on a computer on the same network as the remote. It asks for your remote's IP address and PIN, then downloads the latest release and installs it. It works best in Chrome and Edge. Wait for the remote to show the new screen. If it does not, restart the remote

Or use the install script, which does the same thing from a terminal. On macOS or Linux, run this and answer its questions:

```sh
curl -fsSLO https://github.com/jackhric/r3cui/releases/latest/download/install.sh && sh install.sh
```

On Windows, download [`install.bat`](https://github.com/jackhric/r3cui/releases/latest/download/install.bat) and
double-click it.

<details>
<summary>Install by hand instead</summary>

Download `r3cui-<version>.tar.gz` from the [Releases](https://github.com/jackhric/r3cui/releases) page, open a terminal in
the folder with the file and run this command. Put your PIN and IP address in place of `<PIN>` and `<IP>`

```sh
curl -u 'web-configurator:<PIN>' \
  'http://<IP>/api/system/install/ui?void_warranty=yes' \
  --form 'file=@r3cui-<version>.tar.gz'
```

</details>

## Go back to the original UI

On the remote, hold Menu, open System, tap Uninstall, then hold OK. This removes r3cui and its settings, and the remote
restarts into the original UI

<p align="center">
  <img alt="The menu, with System selected" src="docs/images/guide/s-menu-system.webp" width="24%">
  <img alt="System, with Uninstall at the bottom" src="docs/images/guide/s-system.webp" width="24%">
  <img alt="Uninstall r3cui: hold OK to uninstall" src="docs/images/guide/s-uninstall.webp" width="24%">
</p>

If r3cui fails to start many times in a row, the remote goes back to the original UI by itself

### If you can't use the remote's screen

As a last resort, run `uninstall.sh` (macOS or Linux) or `uninstall.bat` (Windows), from the same
[release](https://github.com/jackhric/r3cui/releases/latest). It asks whether to switch back to the original UI, which
keeps r3cui installed, or to remove r3cui completely:

```sh
curl -fsSLO https://github.com/jackhric/r3cui/releases/latest/download/uninstall.sh && sh uninstall.sh
```

<details>
<summary>By hand</summary>

```sh
curl -u 'web-configurator:<PIN>' -X PUT 'http://<IP>/api/system/install/ui?enable=false'   # original UI
curl -u 'web-configurator:<PIN>' -X DELETE 'http://<IP>/api/system/install/ui'             # remove r3cui
```

</details>

## Credits

r3cui stands on the shoulders of the existing Remote 3 integrations:

- [Kodi integration](https://github.com/albaintor/integration-kodi) by [@albaintor](https://github.com/albaintor)
- [Home Assistant integration](https://github.com/unfoldedcircle/integration-home-assistant) by
  [@zehnm](https://github.com/zehnm) and [Unfolded Circle](https://github.com/unfoldedcircle)

## AI Disclaimer

This project was built with heavy use of [Claude Code](https://claude.com/claude-code).

## License

[GPL-3.0](LICENSE)

r3cui is not made by [Unfolded Circle](https://www.unfoldedcircle.com) and is not supported by them.

Android TV is a trademark of Google LLC. Apple TV is a trademark of Apple Inc., registered in the U.S. and other
countries. r3cui is not made by, affiliated with or endorsed by Google or Apple.
