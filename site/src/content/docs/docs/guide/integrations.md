---
title: Integrations
description: The integrations r3cui has today, what each one does and how to add one.
---

An integration connects r3cui to one program or device. You add it once. Then you pick it for a job: global
control, or the keys and screen of an input.

## What you can add today

| Integration | Volume, inputs, power | Voice | Keys | Screen |
|---|---|---|---|---|
| **Home Assistant** | Yes | Yes | No | No |
| **Kodi** | No | No | Yes | Now playing, library wall |
| **Android TV** | Power only | No | Yes | The app in front |

More are on the way. If you write code, you can [write your own](../../develop/integrations/).

## Add an integration

![Hold Menu, Integrations, Manage integrations, Add integration](../../../../../../docs/images/guide/add-integration.webp)

1. Hold **Menu**.
2. Pick **Integrations**, then **Manage integrations**.
3. Pick **Add integration** and choose one.
4. Fill in what it asks for.

A dot beside each integration shows its state: connected, connecting or unreachable.

:::tip
Long text, such as a Home Assistant token, is easier to paste from a computer. Use the
[r3cui configurator](../configurator/).
:::

## Home Assistant

Home Assistant gives r3cui your receiver or TV. It is the only integration that can be global control today.

You need:

- **Address**: for example `http://homeassistant.local:8123`.
- **Access token**: a long-lived access token. In Home Assistant, open your profile, then **Security**, then
  **Long-lived access tokens**.
- **Allow self-signed certificate**: turn this on only if your Home Assistant uses its own HTTPS certificate.

Your receiver or TV must be a media player in Home Assistant. r3cui uses its volume, its input list and its power.

## Kodi

Kodi gives an input its keys and its screen: what is playing, and the library as a wall of posters.

In Kodi, open **Settings**, **Services**, **Control**. Turn on **Allow remote control via HTTP** and **Allow remote
control from applications on other systems**.

You need:

- **Address**: the name or IP address of the Kodi device.
- **WebSocket port** and **Web server port**: leave these alone unless you changed them in Kodi (9090 and 8080).
- **Username** and **Password**: only if you set them for Kodi's web server.

## Android TV

Android TV gives an input its keys and shows the app in front. It can also be the Power of global control.

You need only the **Address** of the box. The TV then shows a code. Type the code on the remote to pair.

## r3cui bridge

The bridge is not in this list. It is a small helper for the microphone, installed from **System**. See
[Voice and the r3cui bridge](../voice/).
