---
title: Global control
description: Volume, inputs, power and voice work the same on every screen. This is how to set them up.
---

Global control is four jobs that work from any screen: **volume**, **inputs**, **power** and **voice**.

![Volume, inputs, power and voice, each with its key](../../../../../../docs/images/guide/global-control.webp)

| Job | How you use it | What it needs |
|---|---|---|
| Volume | The + and − keys, the touch strip, the mute key | A receiver or TV in Home Assistant |
| Inputs | Hold Home, then pick one | A receiver or TV in Home Assistant that lists its inputs |
| Power | Hold Power until the ring is full | A receiver or TV in Home Assistant, or an Android TV |
| Voice | Hold the voice key and talk | A voice assistant in Home Assistant. See [Voice](../voice/) |

## Set it up

First [add Home Assistant](../integrations/#home-assistant). Then:

![Integrations, Global control, then pick the device](../../../../../../docs/images/guide/global-control-setup.webp)

1. Hold **Menu** and pick **Integrations**.
2. Pick **Global control**.
3. Pick a job, then pick the device for it.

Each job can use a different device. For example, the receiver for volume and inputs, and the TV for power. If you
do not set Power, it follows the device you chose for Inputs.

## Inputs come from the Inputs device

The device you choose for **Inputs** gives r3cui its list of inputs. If your receiver has HDMI 1, KODI and
PLAYSTATION 5, those three appear when you hold Home. Pick one and the receiver switches to it.

You can rename, hide and reorder them. See [Inputs](../inputs/).

## If something is unreachable

If Wi-Fi is down or a device does not answer, the home screen shows one warning row. Tap it to open Integrations
and see which one has a problem.
