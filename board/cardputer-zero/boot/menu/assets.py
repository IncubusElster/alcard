#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Embed printable Alcard Pixel glyphs and the BSP panel initialization commands."""
from pathlib import Path
import sys

font_file, panel_file, output = map(Path, sys.argv[1:])
font = dict(line.split(":") for line in font_file.read_text().splitlines() if ":" in line)
glyphs = [bytes.fromhex(font[f"{code:05X}"]) for code in range(32, 127)]
assert all(len(glyph) == 8 for glyph in glyphs)
panel = panel_file.read_bytes()
assert panel[:16] == b"MIPI DBI" + bytes(7) + bytes([1])
with output.open("w") as stream:
    for name, data in (("panel_init", panel[16:]), ("font_rows", b"".join(glyphs))):
        stream.write(f"static const unsigned char {name}[] = {{\n")
        for pos in range(0, len(data), 16):
            stream.write("    " + ", ".join(f"0x{x:02x}" for x in data[pos:pos+16]) + ",\n")
        stream.write("};\n")
