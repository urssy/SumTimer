"""Writes a soft gradient wallpaper, so screenshots carry nobody's picture."""
import struct
import sys
import zlib

W, H = 1920, 1080
CORNERS = [(58, 36, 104), (232, 118, 84), (26, 92, 140), (240, 176, 120)]


def pixel(x, y):
    u, v = x / (W - 1), y / (H - 1)
    top = [a + (b - a) * u for a, b in zip(CORNERS[0], CORNERS[1])]
    bottom = [a + (b - a) * u for a, b in zip(CORNERS[2], CORNERS[3])]
    return bytes(int(a + (b - a) * v) for a, b in zip(top, bottom))


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


rows = b"".join(b"\0" + b"".join(pixel(x, y) for x in range(W)) for y in range(H))
with open(sys.argv[1], "wb") as out:
    out.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, 8, 2, 0, 0, 0))
              + chunk(b"IDAT", zlib.compress(rows, 6)) + chunk(b"IEND", b""))
