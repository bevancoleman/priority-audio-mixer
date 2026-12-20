#!/usr/bin/env python3
"""Spike M0.4: latency and reliability of `mumble rpc starttalking` / `stoptalking`.

Mumble must be running. Run it NOT connected to a server (or muted/deafened in a private
channel), because starttalking really transmits while it is on.
"""
import statistics, subprocess, sys, time

N = int(sys.argv[1]) if len(sys.argv) > 1 else 200
lat, fails = [], 0
for i in range(N):
    for cmd in ("starttalking", "stoptalking"):
        t = time.perf_counter()
        r = subprocess.run(["mumble", "rpc", cmd], capture_output=True, text=True)
        lat.append((time.perf_counter() - t) * 1000)
        if r.returncode != 0:
            fails += 1
            if fails <= 3:
                print(f"fail {cmd}: rc={r.returncode} {r.stderr.strip()[:200]}")
lat.sort()
print(f"calls={len(lat)} failures={fails}")
print(f"median={statistics.median(lat):.1f} ms  p95={lat[int(len(lat)*.95)]:.1f} ms  max={lat[-1]:.1f} ms")
print("PASS" if fails == 0 and statistics.median(lat) < 50 else "FAIL")
