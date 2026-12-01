"""pychromecast's client against r3cui's FakeTv as a Cast receiver: read what it plays, then seek.

Usage: their_client.py <fake-androidtv>
"""
import socket
import subprocess
import sys
import time
import uuid

import pychromecast

WAIT = 10


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def until(what, done):
    for _ in range(WAIT * 20):
        if done():
            return
        time.sleep(0.05)
    raise AssertionError(f"never happened: {what}")


port = free_port()
fake = subprocess.Popen([sys.argv[1], str(port), "http://tv.test/bunny.jpg"], stdout=subprocess.PIPE, text=True)
try:
    assert fake.stdout.readline().startswith("FakeTv")
    cast = pychromecast.get_chromecast_from_host(("127.0.0.1", port, uuid.uuid4(), "Fake", "Fake TV"))
    cast.wait(timeout=WAIT)
    until("the app in front", lambda: cast.status is not None and cast.status.display_name == "YouTube")
    print("ok  pychromecast connected and read the receiver's status")

    media = cast.media_controller
    until("the media status", lambda: media.status.title == "Big Buck Bunny")
    status = media.status
    assert status.player_state == "PLAYING" and status.duration == 596.0 and status.current_time == 60.0, status
    assert status.images and status.images[0].url == "http://tv.test/bunny.jpg", status.images
    assert status.media_metadata.get("subtitle") == "Blender Foundation"
    print("ok  pychromecast read the title, state, position, length and picture")

    media.seek(120)
    until("the seek", lambda: media.status.current_time == 120.0)
    assert fake.stdout.readline().strip() == "seek to 120"
    print("ok  pychromecast's seek reached the fake")
    cast.disconnect(timeout=WAIT)
finally:
    fake.terminate()
    fake.wait()
