---
title: Voice and the r3cui bridge
description: Hold the voice key and talk to Home Assistant. Why r3cui needs a small bridge to do it.
---

Hold the voice key and talk. Let go when you are done. r3cui shows what was heard, then the answer.

![Hold the voice key and talk, then let go](../../../../../../docs/images/guide/voice.webp)

Your voice goes to a voice assistant in Home Assistant (Assist). The answer is shown as text. It is not spoken.

:::note
Voice is the newest part of r3cui and the least tested.
:::

## Why there is a bridge

The remote gives microphone audio only to integrations of Unfolded Circle's software. r3cui is the screen, not an
integration, so it cannot get the audio directly.

The **r3cui bridge** solves this. It is a small integration that r3cui installs into Unfolded Circle's software.
It does one thing: it receives the audio and hands it to r3cui.

![Voice key, the remote's core, r3cui bridge, r3cui, Home Assistant](../../../../../../docs/images/guide/voice-path.webp)

- The bridge has no settings.
- It is the only place where r3cui uses Unfolded Circle's integrations.
- Installing the bridge does not change your warranty. Installing r3cui already did.

## Set it up

1. [Add Home Assistant](../integrations/#home-assistant), with a voice assistant set up in it.
2. Hold **Menu**, pick **System**, then tap **r3cui bridge**. r3cui installs the bridge, turns the microphone on
   and makes the bridge the remote's voice assistant.
3. Hold **Menu**, pick **Integrations**, then **Global control**, then **Voice**. Pick Home Assistant, then the
   assistant to use.

## If nothing happens

- Hold the key for about one second before you talk. The microphone needs a moment to start.
- Check that **Voice** in Global control has a device.
- Check that **r3cui bridge** in System shows as set up.
