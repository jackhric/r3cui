---
title: Getting started
description: Install r3cui on your Unfolded Circle Remote 3, set it up, and go back to the Normal UI.
---

:::danger[This voids your warranty]
Installing r3cui voids your Remote 3 warranty. The remote keeps a permanent record that a custom UI was installed.
That record stays even if you go back to the Normal UI.
:::

## What you need

- An [Unfolded Circle Remote 3](https://www.unfoldedcircle.com/) with firmware 2.8.4 or newer.
- A computer on the same network as the remote.
- Your remote's IP address and web configurator PIN. Both are in the remote's settings.
- Something for r3cui to control. For the full experience: [Home Assistant](https://www.home-assistant.io) with
  your receiver or TV in it, and [Kodi](https://kodi.tv).

## 1. Install

On macOS or Linux, run this in a terminal and answer its questions:

```sh
curl -fsSLO https://github.com/jackhric/r3cui/releases/latest/download/install.sh && sh install.sh
```

On Windows, download [`install.bat`](https://github.com/jackhric/r3cui/releases/latest/download/install.bat) and
double-click it.

The script asks for the IP address and the PIN, shows the warranty warning, then downloads the latest release and
installs it. Wait for the remote to show the new screen. If it does not, restart the remote.

## 2. Take the tour

r3cui starts with a short tour. It shows what the keys do and lets you try them.

![The five pages of the tour](../../../../../docs/images/guide/tour.webp)

## 3. Set up

Do these in order. Each has its own page.

1. [Add your integrations](../guide/integrations/): Home Assistant, Kodi, Android TV.
2. [Set global control](../guide/global-control/): the device for volume, inputs and power.
3. [Give each input its keys and screen](../guide/inputs/).

Typing on a remote is slow. The [r3cui configurator](../guide/configurator/) lets you do all of this from a
browser.

## Go back to the Normal UI

Run `uninstall.sh` (macOS or Linux) or `uninstall.bat` (Windows) from the same
[release](https://github.com/jackhric/r3cui/releases/latest). It asks whether to switch back to the Normal UI, which
keeps r3cui installed, or to remove r3cui completely.

```sh
curl -fsSLO https://github.com/jackhric/r3cui/releases/latest/download/uninstall.sh && sh uninstall.sh
```

You can also do this on the remote: hold **Menu**, pick **System**, then **Uninstall**.

If r3cui fails to start many times in a row, the remote goes back to the Normal UI by itself.

## Install by hand

Download `r3cui-<version>.tar.gz` from the [latest release](https://github.com/jackhric/r3cui/releases/latest), open
a terminal in the folder with the file and run these. Put your PIN and IP address in place of `<PIN>` and `<IP>`.

```sh
# Install
curl -u 'web-configurator:<PIN>' 'http://<IP>/api/system/install/ui?void_warranty=yes' --form 'file=@r3cui-<version>.tar.gz'
# Go back to the Normal UI
curl -u 'web-configurator:<PIN>' -X PUT 'http://<IP>/api/system/install/ui?enable=false'
# Remove r3cui
curl -u 'web-configurator:<PIN>' -X DELETE 'http://<IP>/api/system/install/ui'
```
