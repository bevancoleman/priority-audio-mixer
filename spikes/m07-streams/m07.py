#!/usr/bin/env python3
"""Spike M0.7: print the properties the match rules use, for every audio stream right now.

Start Discord and Mumble, join a call (or play a test sound), then run this.
"""
import json, subprocess

dump = json.loads(subprocess.run(["pw-dump"], capture_output=True, text=True, check=True).stdout)
for o in dump:
    p = o.get("info", {}).get("props", {})
    cls = p.get("media.class", "")
    if cls in ("Stream/Output/Audio", "Stream/Input/Audio"):
        print(f"{cls:22} binary={p.get('application.process.binary')!r:22} "
              f"name={p.get('application.name')!r:28} media={p.get('media.name')!r}")
