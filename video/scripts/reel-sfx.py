#!/usr/bin/env python3
# Builds the reel's sound-effects track from synthesised sounds (no third-party samples).
# Usage: python3 scripts/reel-sfx.py out.wav   (needs numpy)
import sys, wave, numpy as np

SR = 48000
DUR = 41.0
rng = np.random.default_rng(7)
out = np.zeros(int(SR * DUR))

def env(n, a=0.002, r=0.08):
    t = np.arange(n) / SR
    e = np.minimum(1, t / max(a, 1e-4)) * np.exp(-t / r)
    return e

def put(t, sig, gain):
    i = int(t * SR)
    j = min(len(out), i + len(sig))
    out[i:j] += sig[: j - i] * gain

def tone(f, d, r=0.12, a=0.003, f2=None):
    n = int(d * SR); t = np.arange(n) / SR
    fr = f if f2 is None else np.linspace(f, f2, n)
    ph = 2 * np.pi * np.cumsum(fr) / SR
    return (np.sin(ph) + 0.25 * np.sin(2 * ph)) * env(n, a, r)

def noise(d, lo, hi, r=0.1, a=0.002, sweep=None):
    n = int(d * SR)
    x = rng.standard_normal(n)
    X = np.fft.rfft(x); fr = np.fft.rfftfreq(n, 1 / SR)
    X[(fr < lo) | (fr > hi)] = 0
    y = np.fft.irfft(X, n)
    y /= np.max(np.abs(y)) + 1e-9
    return y * env(n, a, r)

def whoosh(d, lo=300, hi=4000):
    n = int(d * SR)
    y = noise(d, lo, hi, r=10, a=0.001)
    t = np.linspace(0, 1, n)
    return y * np.sin(np.pi * t) ** 2

def mix(*parts):
    n = max(len(x) for _, x in parts); y = np.zeros(n)
    for g, x in parts: y[: len(x)] += g * x
    return y

def click(): return noise(0.03, 1500, 9000, r=0.006)
def thud(): return mix((1, tone(70, 0.35, r=0.12, f2=45)), (0.3, noise(0.08, 60, 400, r=0.03)))
def ping(f): return mix((1, tone(f, 0.6, r=0.18)), (0.5, tone(f * 1.5, 0.6, r=0.12)))
def pop(): return tone(520, 0.12, r=0.04, f2=880)
def chime(base): return sum(tone(base * k, 0.9, r=0.35) * g for k, g in [(1, 1), (1.25, 0.7), (1.5, 0.6)])

# Beat 1: scroll ticks speeding up, a hard stop, "no results"
t = 0.15; gap = 0.2
while t < 1.9:
    put(t, click(), 0.25); t += gap; gap = max(0.035, gap * 0.85)
put(1.93, thud(), 0.9)
put(2.45, tone(660, 0.15, r=0.05), 0.25); put(2.58, tone(495, 0.22, r=0.08), 0.25)
# Beat 2: four notification pings, then a whoosh as they scatter
for at, f in [(3.3, 1320), (4.18, 1480), (5.33, 1175), (6.0, 1568)]:
    put(at, ping(f), 0.22)
put(7.75, whoosh(0.7, 200, 3000), 0.35)
# Beat 3: sheet slides up, tap, saved, the note opens, blocks land, "one note"
put(10.95, whoosh(0.45, 400, 5000), 0.2)
put(11.85, click(), 0.6); put(11.87, tone(180, 0.06, r=0.02), 0.4)
put(12.25, pop(), 0.5); put(12.3, chime(1046), 0.12)
put(13.2, whoosh(0.4, 600, 6000), 0.2)
for at in (13.5, 14.13, 15.0, 15.82):
    put(at, tone(880, 0.08, r=0.03), 0.18)
put(16.95, chime(784), 0.16)
# Beat 4: the note folds into a file, lands on the phone and the laptop; cloud and sign-up crossed out
put(18.9, noise(0.25, 800, 7000, r=0.06), 0.25)
put(20.0, thud(), 0.6); put(20.6, thud(), 0.6)
put(21.85, whoosh(0.22, 1000, 8000), 0.35); put(22.8, whoosh(0.22, 1000, 8000), 0.35)
# Beat 5: typing, files read, the draft writes itself
t = 24.1
while t < 25.45:
    put(t, click(), 0.18 + 0.08 * rng.random()); t += 0.06 + 0.06 * rng.random()
for at in (25.55, 25.95, 26.35):
    put(at, tone(1200, 0.05, r=0.02), 0.12)
for k, f in enumerate([523, 659, 784, 1046, 1318]):
    put(27.6 + k * 0.09, tone(f, 0.7, r=0.25), 0.09)
# Beat 6: note made on the PC, travels, lands on the phone, synced
put(29.6, tone(988, 0.12, r=0.05), 0.25)
put(31.1, whoosh(0.8, 500, 4000), 0.18)
put(31.85, tone(988, 0.12, r=0.05), 0.25)
put(32.6, chime(880), 0.1)
# Beat 7: logo sting, link in bio
for f in (262, 330, 392, 523):
    put(35.5, tone(f, 2.2, r=0.9, a=0.08), 0.09)
put(38.49, pop(), 0.45)

out = np.clip(out, -1, 1)
with wave.open(sys.argv[1], 'wb') as w:
    w.setnchannels(1); w.setsampwidth(2); w.setframerate(SR)
    w.writeframes((out * 32767).astype('<i2').tobytes())
