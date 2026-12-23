#!/usr/bin/env python3
"""Verifica il subsystem PE di un exe Windows: 2=GUI (niente console),
3=console. Prova deterministica che app-desktop non apre un terminale
e che la CLI mantiene la console. Solo stdlib."""
import struct
import sys


def subsystem(path: str) -> int:
    data = open(path, "rb").read()
    if data[:2] != b"MZ":
        raise ValueError(f"{path}: non e' un PE (manca MZ)")
    pe_off = struct.unpack_from("<I", data, 0x3C)[0]
    if data[pe_off:pe_off + 4] != b"PE\0\0":
        raise ValueError(f"{path}: firma PE assente")
    # Optional header: magic 0x20B (PE32+) o 0x10B (PE32); subsystem a +68/+68.
    opt = pe_off + 24
    magic = struct.unpack_from("<H", data, opt)[0]
    if magic not in (0x10B, 0x20B):
        raise ValueError(f"{path}: optional header sconosciuto {magic:#x}")
    return struct.unpack_from("<H", data, opt + 68)[0]


def main() -> int:
    ok = True
    for spec in sys.argv[1:]:
        path, _, expected = spec.rpartition(":")
        got = subsystem(path)
        want = int(expected)
        status = "OK" if got == want else "FAIL"
        if got != want:
            ok = False
        print(f"{status} {path}: subsystem={got} atteso={want} "
              f"({'GUI, niente console' if got == 2 else 'console' if got == 3 else 'altro'})")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
