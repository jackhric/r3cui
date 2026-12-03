#!/usr/bin/env python3
"""Writes the UI's short cue sounds (16 kHz mono 16-bit WAV, the rate the remote's card plays cleanly) into crates/r3cui/remote-ui/assets/sounds, a folder per set.

The remote's speaker is small: it is loudest from 2 to 5 kHz and gives little under 500 Hz, so every set but the
first sits high."""
import math, struct, sys, wave
from pathlib import Path

RATE = 16000
# Nothing is made this near half the rate or over it: it would come out as some other pitch.
TOP = 7000
PEAK = 0.9
OUT = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parent.parent / "crates/r3cui/remote-ui/assets/sounds"


def silence(ms):
    return [0.0] * (RATE * ms // 1000)


def held(freq, ms):
    """A plain tone: up in 5 ms, held for its first two fifths, then dying away."""
    n = RATE * ms // 1000
    return [min(1.0, i / (RATE * 0.005)) * min(1.0, (n - i) / (0.6 * n)) ** 2 * math.sin(math.tau * freq * i / RATE) for i in range(n)]


def struck(freq, ms, partials=((1, 1.0),), decay=None):
    """A struck note: each partial (multiple of `freq`, level) rings and dies away, the higher ones sooner."""
    n = RATE * ms // 1000
    decay = decay or ms / 4
    out = []
    for i in range(n):
        t = i / RATE * 1000
        s = sum(level * math.exp(-t / (decay / mult ** 0.5)) * math.sin(math.tau * freq * mult * i / RATE) for mult, level in partials if freq * mult < TOP)
        out.append(min(1.0, i / (RATE * 0.002)) * min(1.0, (n - i) / (RATE * 0.005)) * s)
    return out


def glide(start, end, ms, decay=None):
    """A tone sliding from one pitch to another, each octave given the same time."""
    n = RATE * ms // 1000
    phase, out = 0.0, []
    for i in range(n):
        phase += math.tau * start * (end / start) ** (i / n) / RATE
        fade = math.exp(-(i / RATE * 1000) / decay) if decay else 1.0
        out.append(min(1.0, i / (RATE * 0.003)) * min(1.0, (n - i) / (RATE * 0.01)) * fade * math.sin(phase))
    return out


def save(group, name, samples):
    top = max(abs(s) for s in samples) or 1.0
    folder = OUT / group
    folder.mkdir(parents=True, exist_ok=True)
    with wave.open(str(folder / f"{name}.wav"), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(b"".join(struct.pack("<h", int(s / top * PEAK * 32767)) for s in samples))


BELL = ((1, 1.0), (2.76, 0.35), (5.4, 0.12))

# Plain tones, the first set: low for an error, but not under what the speaker can give.
save("classic", "confirm", held(1320, 45))
save("classic", "success", held(988, 55) + held(1319, 90))
save("classic", "error", held(440, 70) + held(330, 120))

# Small bells: one note, a rising fifth, a falling pair a semitone off true.
save("glass", "confirm", struck(2637, 110, BELL))
save("glass", "success", struck(2093, 90, BELL) + struck(3136, 220, BELL))
save("glass", "error", struck(2349, 110, BELL + ((1.06, 0.6),)) + struck(1661, 200, BELL + ((1.06, 0.6),)))

# Chirps: up for yes, further up for done, down twice for no.
save("blip", "confirm", glide(2200, 3400, 45))
save("blip", "success", glide(1900, 2800, 60) + silence(25) + glide(2800, 4200, 90, decay=60))
save("blip", "error", glide(3200, 1900, 80) + silence(40) + glide(2600, 1500, 110, decay=70))

# Ticks: the least sound that still says something.
save("tick", "confirm", struck(4000, 25, decay=6))
save("tick", "success", struck(3600, 25, decay=6) + silence(55) + struck(4800, 40, decay=10))
save("tick", "error", struck(2600, 22, decay=6) + silence(45) + struck(2600, 22, decay=6) + silence(45) + struck(2200, 35, decay=9))
