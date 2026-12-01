"""pyatv's client against r3cui's FakeAppleTv: pair with the code it prints, then drive it.

Usage: their_client.py <fake-appletv>
"""
import asyncio
import socket
import sys

import pyatv
from pyatv.conf import AppleTV, ManualService
from pyatv.const import PowerState, Protocol

WAIT = 10


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


async def until(what, done):
    for _ in range(WAIT * 20):
        if done():
            return
        await asyncio.sleep(0.05)
    raise AssertionError(f"never happened: {what}")


async def main():
    port = free_port()
    fake = await asyncio.create_subprocess_exec(sys.argv[1], str(port), stdout=asyncio.subprocess.PIPE)
    lines = []

    async def read():
        while line := await fake.stdout.readline():
            lines.append(line.decode().strip())

    reader = asyncio.ensure_future(read())
    loop = asyncio.get_running_loop()
    try:
        await until("the fake listening", lambda: any(line.startswith("FakeAppleTv") for line in lines))
        conf = AppleTV("127.0.0.1", "fake")
        conf.add_service(ManualService("fake", Protocol.Companion, port, {}))

        pairing = await pyatv.pair(conf, Protocol.Companion, loop, name="pyatv")
        await pairing.begin()
        await until("a code on the fake's screen", lambda: any(line.startswith("pairing code:") for line in lines))
        pairing.pin(int([line for line in lines if line.startswith("pairing code:")][-1].split()[-1]))
        await pairing.finish()
        assert pairing.has_paired
        credentials = pairing.service.credentials
        await pairing.close()
        print("ok  pyatv paired with the code")

        conf.set_credentials(Protocol.Companion, credentials)
        atv = await pyatv.connect(conf, loop)
        assert atv.power.power_state == PowerState.On
        await atv.remote_control.up()
        await atv.remote_control.select()
        await atv.remote_control.menu()
        await atv.remote_control.next()
        apps = {app.identifier: app.name for app in await atv.apps.app_list()}
        assert "com.fake.player" in apps, apps
        await atv.apps.launch_app("com.fake.player")
        await atv.power.turn_off()
        await until("pyatv seeing the TV asleep", lambda: atv.power.power_state == PowerState.Off)
        await atv.power.turn_on()
        await until("pyatv seeing the TV awake", lambda: atv.power.power_state == PowerState.On)
        await asyncio.gather(*atv.close())
        wanted = ["pressed Up", "pressed Select", "pressed Menu", "media NextTrack", "launched com.fake.player", "pressed Sleep", "pressed Wake"]
        await until(f"the fake seeing {wanted}", lambda: all(w in lines for w in wanted))
        print("ok  pyatv verified, opened its sessions, pressed buttons, listed and launched apps, slept and woke the TV")
    finally:
        fake.terminate()
        await fake.wait()
        reader.cancel()


asyncio.run(main())
