#!/usr/bin/env python3
"""Wraps a GameCube main.dol in a minimal ELF (32-bit big-endian PowerPC
executable: one program header per DOL section, plus the bss), so Ghidra's
own ELF loader can take it headless. The GameCube loader extension asks
questions in a dialog, which a headless run can't answer.
Usage: dol2elf.py main.dol out.elf"""
import struct
import sys


def main(src, dst):
    d = open(src, "rb").read()
    offs = struct.unpack(">18I", d[0:72])
    addrs = struct.unpack(">18I", d[72:144])
    sizes = struct.unpack(">18I", d[144:216])
    bss_addr, bss_size, entry = struct.unpack(">3I", d[216:228])
    secs = [(i, offs[i], addrs[i], sizes[i]) for i in range(18) if sizes[i]]
    ph = []
    body = b""
    base = 52 + 32 * (len(secs) + 1)
    for i, off, addr, size in secs:
        flags = 5 if i < 7 else 6  # text: R+X, data: R+W
        ph.append((1, base + len(body), addr, addr, size, size, flags, 32))
        body += d[off:off + size]
        body += b"\0" * (-len(body) % 32)
    ph.append((1, base + len(body), bss_addr, bss_addr, 0, bss_size, 6, 32))
    ehdr = struct.pack(
        ">16sHHIIIIIHHHHHH",
        b"\x7fELF\x01\x02\x01" + b"\0" * 9,
        2, 20, 1, entry, 52, 0, 0, 52, 32, len(ph), 40, 0, 0,
    )
    out = ehdr + b"".join(struct.pack(">8I", *p) for p in ph) + body
    open(dst, "wb").write(out)
    print(f"{dst}: {len(secs)} sections + bss, entry {entry:#010x}")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
