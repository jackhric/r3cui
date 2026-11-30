---
title: The r3cui configurator
description: Set up r3cui from a browser on your computer or phone, with a real keyboard.
---

The r3cui configurator is a web page that the remote serves. It has the same settings as **Integrations** on the
remote: integrations, global control and inputs. Use it when you have something long to type or paste, such as a
Home Assistant token.

![System, Configure, then the page in your browser](../../../../../../docs/images/guide/configurator.webp)

## Turn it on

1. Hold **Menu** and pick **System**.
2. Tap **Configure**, then **Turn on**.
3. Scan the QR code with your phone. Or type the address shown into a browser and enter the key.

Your computer or phone must be on the same Wi-Fi as the remote.

## The key

The remote shows a key like `ABCDE-FGHJK`. The page asks for it. Capital letters, the dash and spaces do not
matter.

- **New key** makes a new key and signs out everyone.
- **Turn off** stops the page.
- Five wrong keys lock it for one minute.
- It stays on after a restart, until you turn it off.

A dot beside the battery shows that someone is connected.

## Two configurators

The System page has two tiles with similar names. They are different things.

| Tile | Whose | What it sets up |
|---|---|---|
| **Configure** | r3cui | r3cui's integrations, global control and inputs |
| **Web configurator** | Unfolded Circle | The remote itself. Its PIN is the one you used to install r3cui |

## For developers

The same switch also opens remote control: a way to press keys and take screenshots from a computer. See
[Drive the remote](../../develop/remote-control/).
