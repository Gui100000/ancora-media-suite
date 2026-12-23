#!/usr/bin/env python3
"""Genera la fixture sintetica per il test visivo (solo file sintetici).

Video con 5 segmenti di colore distinto (rosso, verde, blu, giallo,
magenta): thumbnail al 50% = blu, frame hover al 75% = giallo, cosi'
griglia e hover sono distinguibili a occhio e via script.
Uso: visual_fixture.py <cartella> [ffmpeg]
"""
import subprocess
import sys
from pathlib import Path

COLORS = ["red", "green", "blue", "yellow", "magenta"]


def run(cmd):
    print("+", " ".join(cmd))
    subprocess.run(cmd, check=True)


def main():
    out = Path(sys.argv[1])
    ffmpeg = sys.argv[2] if len(sys.argv) > 2 else "ffmpeg"
    out.mkdir(parents=True, exist_ok=True)
    inputs = []
    for color in COLORS:
        inputs += ["-f", "lavfi", "-i", f"color={color}:s=640x360:d=1:r=10"]
    concat = "".join(f"[{i}]" for i in range(len(COLORS))) + "concat=n=5:v=1:a=0"
    run([ffmpeg, "-y", "-v", "error", *inputs, "-filter_complex", concat,
         "-c:v", "libx264", "-pix_fmt", "yuv420p", str(out / "video-colori.mp4")])
    run([ffmpeg, "-y", "-v", "error", "-f", "lavfi",
         "-i", "color=cyan:s=320x240:d=1", "-frames:v", "1",
         str(out / "immagine.png")])
    run([ffmpeg, "-y", "-v", "error", "-f", "lavfi",
         "-i", "sine=frequency=440:d=2", "-c:a", "libmp3lame",
         str(out / "audio.mp3")])
    print("fixture in", out)


if __name__ == "__main__":
    main()
