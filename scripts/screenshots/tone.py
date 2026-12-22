"""Stand-in audio for the screenshots: endless raw s16le mono 48 kHz on stdout, paced at about real time.
usage: tone.py speech|music|game LEVEL   (LEVEL 0..1)"""
import math, random, signal, struct, sys, time

signal.signal(signal.SIGPIPE, signal.SIG_DFL)  # the player is killed to end a take: stop quietly
kind, level = sys.argv[1], float(sys.argv[2])
rate, block = 48000, 2400
t = 0
random.seed(7)
while True:
    out = []
    for i in range(block):
        x = (t + i) / rate
        if kind == "speech":
            # a voice-like buzz with a syllable rhythm
            env = 0.55 + 0.45 * math.sin(2 * math.pi * 3.2 * x) ** 2
            v = (math.sin(2 * math.pi * 140 * x) + 0.5 * math.sin(2 * math.pi * 280 * x)
                 + 0.3 * math.sin(2 * math.pi * 910 * x) + 0.25 * (random.random() - 0.5)) * env / 1.8
        elif kind == "music":
            v = (math.sin(2 * math.pi * 262 * x) + math.sin(2 * math.pi * 330 * x)
                 + math.sin(2 * math.pi * 392 * x)) / 3
        else:
            v = (math.sin(2 * math.pi * 90 * x) * (0.6 + 0.4 * math.sin(2 * math.pi * 1.1 * x))
                 + 0.4 * (random.random() - 0.5)) / 1.4
        out.append(int(max(-1, min(1, v * level)) * 32767))
    sys.stdout.buffer.write(struct.pack("<%dh" % block, *out))
    sys.stdout.buffer.flush()
    t += block
    time.sleep(block / rate * 0.9)
