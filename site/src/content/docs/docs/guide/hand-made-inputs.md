---
title: Hand-made inputs
description: What a hand-made input is, when you need one, and why we do not recommend them.
---

A hand-made input is an input you add yourself. It does not come from your receiver or TV.

:::caution[Not recommended]
Use a hand-made input only if no device can give r3cui a list of inputs.
:::

## Why we do not like them

![An input from your receiver switches the receiver. A hand-made input sends nothing](../../../../../../docs/images/guide/hand-made.webp)

When you pick an input that came from your receiver, r3cui tells the receiver to switch. The remote and the room
always agree.

When you pick a hand-made input, **r3cui sends nothing**. It only changes which integration gets the keys and what
the screen shows. So:

- You must switch the receiver or TV yourself, with another remote.
- The remote can show one input while the room is on another.
- If someone changes the input another way, r3cui does not know.

A remote that can disagree with the room is confusing. That is the reason r3cui prefers a real Inputs device.

## When one makes sense

- You have no receiver or TV that Home Assistant can control.
- You have one screen and one device, for example a TV that is always on Kodi.

In these setups there is nothing to switch, so nothing can disagree.

## Make one

![Add input is the last row of Inputs](../../../../../../docs/images/guide/hand-made-input.webp)

1. Hold **Menu**, pick **Integrations**, then **Inputs**.
2. Pick **Add input**, the last row.
3. Give it a name.
4. Pick what its **Remote** and **Screen** slots use.

A hand-made input sits in the same list as the others. You can rename, hide, move and delete it. An input that
came from a device can be hidden but not deleted.
