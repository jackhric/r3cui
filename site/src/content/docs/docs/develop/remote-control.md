---
title: Drive the remote
description: Press keys, open pages and take screenshots on a running r3cui from your computer, with r3ctl.
---

`r3ctl` is a small program that controls a running r3cui over the network. Use it to test on a real remote, or
to script the desktop demo.

## Connect

On the remote, turn on the [r3cui configurator](../../guide/configurator/). It shows a key. Then:

```sh
cargo install --path crates/r3ctl
r3ctl connect 192.168.1.50 ABCDE-FGHJK
```

Use your remote's address and its key. `r3ctl` remembers them.

## Use it

`r3ctl` alone opens a shell. `r3ctl <command>` runs one command and prints JSON, for scripts.

```text
r3> state                 the page, the input, the battery
r3> key ok                tap a key
r3> hold home 1200        hold a key, in milliseconds
r3> touch 240 400         tap the screen (480×800)
r3> page integrations     open a page by name
r3> screenshot shot.png   save a picture of the screen
r3> help                  every command
```

There is no power key over the network. Switching the remote off stays physical.

## Steps files

The same commands, one per line in a file, drive the desktop app and take pictures on the way:

```sh
cargo run -p r3cui -- --demo --steps scripts/tour.steps --out shots/
```

`scripts/tour.steps` visits every page. Run it before and after a change to the screens and compare the
pictures.

The full list of commands and the protocol are in [docs/configurator.md](https://github.com/jackhric/r3cui/blob/main/docs/configurator.md).
