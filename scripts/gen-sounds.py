#!/usr/bin/env python3
"""Writes the UI's short cue sounds (16 kHz mono 16-bit WAV) into crates/r3cui/assets/sounds."""
import math, struct, sys, wave
from pathlib import Path

RATE = 16000
OUT = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parent.parent / "crates/r3cui/assets/sounds"


# Each part comes up in 5 ms, holds for its first two fifths, then dies away: full scale, because the remote's
# speaker is small.
def tone(parts, peak=0.95):
    samples = []
    for freq, ms in parts:
        n = RATE * ms // 1000
        for i in range(n):
            fade = min(1.0, (n - i) / (0.6 * n))
            env = min(1.0, i / 80) * fade ** 2
            samples.append(peak * env * math.sin(2 * math.pi * freq * i / RATE))
    return samples


def save(name, samples):
    OUT.mkdir(parents=True, exist_ok=True)
    with wave.open(str(OUT / f"{name}.wav"), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(b"".join(struct.pack("<h", int(max(-1, min(1, s)) * 32767)) for s in samples))


save("confirm", tone([(1320, 45)]))
save("success", tone([(988, 55), (1319, 90)]))
# Low for an error, but not under what the speaker can give.
save("error", tone([(440, 70), (330, 120)]))
