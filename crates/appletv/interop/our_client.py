"""r3cui's Apple TV client against pyatv's own fake Companion Apple TV.

Usage: our_client.py <pyatv checkout> <appletv-pair> <appletv-watch>
"""
import asyncio
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, sys.argv[1])
from tests.fake_device.companion import FakeCompanionService, FakeCompanionState  # noqa: E402

from pyatv.auth.server_auth import PIN_CODE  # noqa: E402
from pyatv.protocols.companion.api import SystemStatus  # noqa: E402

PAIR, WATCH = sys.argv[2], sys.argv[3]
WAIT = 10


async def until(what, done):
    for _ in range(WAIT * 20):
        if done():
            return
        await asyncio.sleep(0.05)
    raise AssertionError(f"never happened: {what}")


async def watch(address, credentials, *key):
    return await asyncio.create_subprocess_exec(WATCH, address, credentials, *key, stdout=asyncio.subprocess.PIPE)


async def lines_until(process, wanted):
    seen = []
    async def read():
        while line := await process.stdout.readline():
            seen.append(line.decode().strip())
            if wanted in seen[-1]:
                return
    try:
        await asyncio.wait_for(read(), WAIT)
    except asyncio.TimeoutError:
        pass
    assert seen and wanted in seen[-1], f"expected a line with {wanted!r}, got {seen}"


async def main():
    state = FakeCompanionState()
    server = await asyncio.get_running_loop().create_server(lambda: FakeCompanionService(state), "127.0.0.1", 0)
    address = f"127.0.0.1:{server.sockets[0].getsockname()[1]}"
    with tempfile.TemporaryDirectory() as tmp:
        credentials = str(Path(tmp) / "credentials.txt")

        pair = await asyncio.create_subprocess_exec(PAIR, address, credentials, stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE)
        out, _ = await asyncio.wait_for(pair.communicate(f"0000\n{PIN_CODE}\n".encode()), WAIT)
        assert pair.returncode == 0 and state.has_paired, out.decode()
        assert b"does not match" in out, "the wrong code was not refused first"
        print("ok  paired with the code, after a wrong one")

        tv = await watch(address, credentials, "ok")
        await until("select pressed", lambda: state.latest_button == "select")
        assert state.tv_rc_protocol_version == "1.2", "no TV remote session was opened"
        assert state.service_type == "com.apple.tvremoteservices" and state.system_info
        assert {"SystemStatus", "TVSystemStatus"} <= state.interests
        await lines_until(tv, "Awake")
        state.system_status = SystemStatus.Asleep
        await lines_until(tv, "Asleep")
        tv.terminate()
        await tv.wait()
        print("ok  session opened, button pressed, power state fetched and followed")

        for key, button in [("menu", "menu"), ("home", "home"), ("playpause", "play_pause"), ("next", "next"), ("previous", "previous")]:
            tv = await watch(address, credentials, key)
            await until(f"{key} pressed", lambda: state.latest_button == button)
            tv.terminate()
            await tv.wait()
        print("ok  menu, home, play/pause, next and previous arrive")

        state.powered_on = True
        tv = await watch(address, credentials, "sleep")
        await until("the TV put to sleep", lambda: not state.powered_on)
        tv.terminate()
        await tv.wait()
        tv = await watch(address, credentials, "wake")
        await until("the TV woken", lambda: state.powered_on)
        tv.terminate()
        await tv.wait()
        print("ok  sleep and wake")

        stranger = str(Path(tmp) / "stranger.txt")
        parts = Path(credentials).read_text().strip().split(":")
        Path(stranger).write_text(":".join(["ab" * 32] + parts[1:]) + "\n")
        tv = await watch(address, stranger)
        await lines_until(tv, "NotPaired")
        tv.terminate()
        await tv.wait()
        print("ok  credentials for another TV are reported as needing pairing")
    server.close()


asyncio.run(main())
