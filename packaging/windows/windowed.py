"""Marks a copy of a program as one with windows, so that Windows opens no console for it.

    python windowed.py kata-cli.exe kata.exe
"""

import struct
import sys

WINDOWED, CONSOLE = 2, 3

source, result = sys.argv[1:]
with open(source, "rb") as file:
    data = bytearray(file.read())
header = struct.unpack_from("<I", data, 0x3C)[0]
assert data[header : header + 4] == b"PE\0\0", "not a Windows program"
# The subsystem is 68 bytes into the optional header, which follows 24 bytes of other headers.
at = header + 24 + 68
assert struct.unpack_from("<H", data, at)[0] == CONSOLE, "not a console program"
struct.pack_into("<H", data, at, WINDOWED)
with open(result, "wb") as file:
    file.write(data)
