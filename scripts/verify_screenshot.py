#!/usr/bin/env python3
"""Verifica automatica degli screenshot del test visivo.

Solo stdlib (decoder PNG minimale, 8 bit RGB/RGBA non interlacciato):
fallisce se lo screenshot e' piccolo, quasi monocromatico (schermo
nero/bianco), senza colori saturi (miniatura video assente) o se
griglia e hover sono identici (hover-preview non cambiata).

Uso: verify_screenshot.py <01-grid.png> <02-hover.png> [03-player.png] [04-editor.png] [05-tools.png]
"""
import struct
import sys
import zlib
from pathlib import Path


def decode_png(path):
    data = Path(path).read_bytes()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", f"{path}: non e' un PNG"
    pos, idat, width, height, color_type = 8, b"", 0, 0, 6
    while pos < len(data):
        length, kind = struct.unpack(">I4s", data[pos:pos + 8])
        chunk = data[pos + 8:pos + 8 + length]
        if kind == b"IHDR":
            width, height, depth, color_type = struct.unpack(">IIBB", chunk[:10])
            assert depth == 8 and color_type in (2, 6), \
                f"{path}: formato PNG non supportato depth={depth} type={color_type}"
        elif kind == b"IDAT":
            idat += chunk
        pos += 12 + length
    bpp = 4 if color_type == 6 else 3
    raw = zlib.decompress(idat)
    stride = width * bpp
    pixels = bytearray(height * stride)
    prev = bytearray(stride)
    src = 0
    for y in range(height):
        filt = raw[src]
        line = bytearray(raw[src + 1:src + 1 + stride])
        src += 1 + stride
        for i in range(stride):
            left = line[i - bpp] if i >= bpp else 0
            up = prev[i]
            up_left = prev[i - bpp] if i >= bpp else 0
            if filt == 1:
                line[i] = (line[i] + left) & 0xFF
            elif filt == 2:
                line[i] = (line[i] + up) & 0xFF
            elif filt == 3:
                line[i] = (line[i] + (left + up) // 2) & 0xFF
            elif filt == 4:
                p = left + up - up_left
                pa, pb, pc = abs(p - left), abs(p - up), abs(p - up_left)
                pred = left if pa <= pb and pa <= pc else (up if pb <= pc else up_left)
                line[i] = (line[i] + pred) & 0xFF
        pixels[y * stride:(y + 1) * stride] = line
        prev = line
    return width, height, bpp, pixels


def stats(path):
    width, height, bpp, px = decode_png(path)
    colors, saturated, total = set(), 0, 0
    for i in range(0, len(px), bpp * 7):  # campione 1 pixel su 7
        r, g, b = px[i], px[i + 1], px[i + 2]
        colors.add((r, g, b))
        if max(r, g, b) - min(r, g, b) > 120:
            saturated += 1
        total += 1
    frac = saturated / total
    print(f"{path}: {width}x{height}, colori distinti (campione)={len(colors)}, "
          f"pixel saturi={frac:.2%}")
    assert width >= 1000 and height >= 600, f"{path}: dimensioni troppo piccole"
    assert len(colors) > 20, f"{path}: quasi monocromatico (schermo vuoto?)"
    assert frac > 0.005, f"{path}: nessun colore saturo, miniatura video assente?"
    return width, height, bpp, px


def main():
    grid = stats(sys.argv[1])
    hover = stats(sys.argv[2])
    assert grid[:3] == hover[:3], "dimensioni griglia/hover diverse"
    a, b, bpp = grid[3], hover[3], grid[2]
    diff = sum(1 for i in range(0, len(a), bpp * 7)
               if a[i:i + 3] != b[i:i + 3])
    total = len(range(0, len(a), bpp * 7))
    print(f"pixel diversi griglia vs hover: {diff}/{total} = {diff / total:.2%}")
    assert diff / total > 0.001, "hover identico alla griglia: frame non cambiato"
    if len(sys.argv) > 3:
        # Player in pausa su frame colorato: molta piu' area satura
        # della griglia (frame grande al centro) e diverso dalla griglia.
        player = stats(sys.argv[3])
        _, _, bpp_p, px = player
        saturated = total_p = 0
        for i in range(0, len(px), bpp_p * 7):
            r, g, b = px[i], px[i + 1], px[i + 2]
            if max(r, g, b) - min(r, g, b) > 120:
                saturated += 1
            total_p += 1
        frac = saturated / total_p
        print(f"player: pixel saturi={frac:.2%} (frame colorato atteso > 5%)")
        assert frac > 0.05, "player: frame colorato assente o troppo piccolo"
        assert player[:3] == grid[:3], "dimensioni player/griglia diverse"
        diff_p = sum(1 for i in range(0, len(a), bpp * 7)
                     if a[i:i + 3] != px[i:i + 3])
        print(f"pixel diversi griglia vs player: {diff_p / total:.2%}")
        assert diff_p / total > 0.05, "player identico alla griglia: vista non aperta"
    if len(sys.argv) > 4:
        # Editor: anteprima frame colorata + timeline/testo/export,
        # diverso da griglia e player.
        editor = stats(sys.argv[4])
        _, _, bpp_e, px_e = editor
        saturated_e = total_e = 0
        for i in range(0, len(px_e), bpp_e * 7):
            r, g, b = px_e[i], px_e[i + 1], px_e[i + 2]
            if max(r, g, b) - min(r, g, b) > 120:
                saturated_e += 1
            total_e += 1
        frac_e = saturated_e / total_e
        print(f"editor: pixel saturi={frac_e:.2%} (anteprima frame attesa > 3%)")
        assert frac_e > 0.03, "editor: anteprima frame assente o troppo piccola"
        assert editor[:3] == grid[:3], "dimensioni editor/griglia diverse"
        diff_e = sum(1 for i in range(0, len(a), bpp * 7)
                     if a[i:i + 3] != px_e[i:i + 3])
        print(f"pixel diversi griglia vs editor: {diff_e / total:.2%}")
        assert diff_e / total > 0.05, "editor identico alla griglia: vista non aperta"
    if len(sys.argv) > 5:
        # Strumenti: vista testuale (niente area satura attesa):
        # dimensioni, non monocromatico, molto diversa dalla griglia.
        w, h, bpp_t, px_t = decode_png(sys.argv[5])
        colors = set()
        for i in range(0, len(px_t), bpp_t * 7):
            colors.add((px_t[i], px_t[i + 1], px_t[i + 2]))
        print(f"{sys.argv[5]}: {w}x{h}, colori distinti (campione)={len(colors)}")
        assert w >= 1000 and h >= 600, "strumenti: dimensioni troppo piccole"
        assert len(colors) > 20, "strumenti: quasi monocromatico (schermo vuoto?)"
        assert (w, h, bpp_t) == grid[:3], "dimensioni strumenti/griglia diverse"
        diff_t = sum(1 for i in range(0, len(a), bpp * 7)
                     if a[i:i + 3] != px_t[i:i + 3])
        print(f"pixel diversi griglia vs strumenti: {diff_t / total:.2%}")
        assert diff_t / total > 0.05, "strumenti identico alla griglia: vista non aperta"
    print("verifica screenshot OK")


if __name__ == "__main__":
    main()
