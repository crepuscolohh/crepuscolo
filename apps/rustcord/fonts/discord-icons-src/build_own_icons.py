"""Crepuscolo's own 24x24 icons -> ../own-icons.ttf.

They stand in, off Windows, for the few Segoe icons Discord's set has no
likeness of. Needs nothing but Python:
  python build_own_icons.py
Glyphs fill the em box like those of build_icon_font.py. An icon is a list of
contours (points on the 24x24 grid, y down): solid ones turn clockwise, holes
the other way.
"""
import math
import os
import struct

UPM = 2048
S = UPM / 24.0


def rect(x0, y0, x1, y1):
    return [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]


def circle(cx, cy, r, n=48):
    return [(cx + r * math.cos(2 * math.pi * i / n), cy + r * math.sin(2 * math.pi * i / n)) for i in range(n)]


def bar(x0, y, x1, r):
    """A horizontal line with round ends."""
    right = [(x1 + r * math.cos(a), y + r * math.sin(a)) for a in (math.pi * (i / 12 - 0.5) for i in range(13))]
    left = [(x0 - r * math.cos(a), y - r * math.sin(a)) for a in (math.pi * (i / 12 - 0.5) for i in range(13))]
    return right + left


def line(x0, y0, x1, y1, r):
    """The same between any two points."""
    d = math.atan2(y1 - y0, x1 - x0)
    end = [(x1 + r * math.cos(d + a), y1 + r * math.sin(d + a)) for a in (math.pi * (i / 12 - 0.5) for i in range(13))]
    start = [(x0 - r * math.cos(d + a), y0 - r * math.sin(d + a)) for a in (math.pi * (i / 12 - 0.5) for i in range(13))]
    return end + start


def round_rect(x0, y0, x1, y1, r):
    turns = [(x1 - r, y0 + r, -90), (x1 - r, y1 - r, 0), (x0 + r, y1 - r, 90), (x0 + r, y0 + r, 180)]
    return [(cx + r * math.cos(math.radians(a + d)), cy + r * math.sin(math.radians(a + d))) for cx, cy, a in turns for d in range(0, 91, 9)]


def ellipse(cx, cy, rx, ry, n=48):
    return [(cx + rx * math.cos(2 * math.pi * i / n), cy + ry * math.sin(2 * math.pi * i / n)) for i in range(n)]


def both_sides(*lines):
    return [line(*l) for l in lines] + [line(24 - x0, y0, 24 - x1, y1, r) for x0, y0, x1, y1, r in lines]


def hole(contour):
    return contour[::-1]


def corners(shape):
    """A contour of the top left corner, in all four."""
    flip_x = [(24 - x, y) for x, y in shape][::-1]
    return [shape, flip_x, [(x, 24 - y) for x, y in shape][::-1], [(x, 24 - y) for x, y in flip_x][::-1]]


ICONS = {
    # Full screen, and back.
    0xE740: corners([(3, 3), (10, 3), (10, 5.2), (5.2, 5.2), (5.2, 10), (3, 10)]),
    0xE73F: corners([(7.8, 3), (10, 3), (10, 10), (3, 10), (3, 7.8), (7.8, 7.8)]),
    # A clock.
    0xE823: [circle(12, 12, 10), hole(circle(12, 12, 7.8)), [(10.9, 6.5), (13.1, 6.5), (13.1, 11.4), (16.4, 14.2), (15, 15.9), (10.9, 12.5)]],
    # Upload: an arrow out of a tray.
    0xE898: [[(12, 2), (17.6, 7.6), (16, 9.2), (13.1, 6.3), (13.1, 16), (10.9, 16), (10.9, 6.3), (8, 9.2), (6.4, 7.6)],
             [(3, 14), (5.2, 14), (5.2, 19.8), (18.8, 19.8), (18.8, 14), (21, 14), (21, 22), (3, 22)]],
    # A poll: three results.
    0xE8FD: [bar(4.5, 5.5, 13, 1.9), bar(4.5, 12, 19.5, 1.9), bar(4.5, 18.5, 9, 1.9)],
    # A painter's palette.
    0xE790: [circle(12, 12, 10), hole(circle(7, 10.5, 1.6)), hole(circle(10.5, 6.7, 1.6)), hole(circle(15.3, 7.3, 1.6)),
             hole(circle(16.6, 15.6, 3.1))],
    # A house.
    0xE80F: [[(12, 2.5), (22, 11.2), (20.6, 12.9), (19.5, 12), (19.5, 21), (4.5, 21), (4.5, 12), (3.4, 12.9), (2, 11.2)],
             hole(rect(9.8, 14, 14.2, 21))],
    # The title bar's tools: a key, a bug, a keyboard, a camera, sliders, a
    # bookmark, a target.
    0xE8D7: [circle(7.6, 16.4, 5.6), hole(circle(7.6, 16.4, 2.6)), line(11.4, 12.6, 20.4, 3.6, 1.25), line(16.4, 7.6, 19.4, 10.6, 1.25), line(19.6, 4.4, 21.6, 6.4, 1.25)],
    0xEBE8: [ellipse(12, 14.4, 5.4, 6.9), hole(rect(11.2, 11, 12.8, 21)), [(8.2, 7.4), (9, 5.2), (10.6, 4), (13.4, 4), (15, 5.2), (15.8, 7.4)]]
            + both_sides((3, 7.8, 7.2, 10.8, 0.95), (2.4, 14.4, 6.8, 14.4, 0.95), (3, 21, 7.2, 18, 0.95), (8.2, 2, 9.8, 4.4, 0.85)),
    0xE765: [round_rect(1.8, 5, 22.2, 19, 2.8), hole(round_rect(7.4, 14.4, 16.6, 16.4, 0.9))]
            + [hole(circle(x, y, 1.05)) for y in (8.4, 11.7) for x in (5.6, 8.8, 12, 15.2, 18.4)],
    0xE722: [round_rect(1.8, 6.4, 22.2, 20.4, 3), [(7, 6.8), (8.7, 3.6), (15.3, 3.6), (17, 6.8)], hole(circle(12, 13.2, 4.7)), circle(12, 13.2, 2.7)],
    0xE9E9: [bar(3, 5.6, 21, 0.95), bar(3, 12, 21, 0.95), bar(3, 18.4, 21, 0.95), circle(8.4, 5.6, 2.7), circle(15.8, 12, 2.7), circle(7, 18.4, 2.7)],
    0xE8A4: [[(6.4, 2.2), (17.6, 2.2), (18.8, 3.4), (18.8, 21.6), (12, 16.9), (5.2, 21.6), (5.2, 3.4)]],
    0xEA3A: [circle(12, 12, 10), hole(circle(12, 12, 7.8)), circle(12, 12, 3.8)],
}


def glyph(contours):
    pts = [[(round(x * S), round(UPM - y * S)) for x, y in c] for c in contours]
    xs, ys = [x for c in pts for x, _ in c], [y for c in pts for _, y in c]
    out = struct.pack('>hhhhh', len(pts), min(xs), min(ys), max(xs), max(ys))
    end = -1
    for c in pts:
        end += len(c)
        out += struct.pack('>H', end)
    out += struct.pack('>H', 0)  # no instructions
    out += b'\x01' * (end + 1)  # every point is on its contour, coordinates as words
    for axis in (0, 1):
        at = 0
        for p in (p for c in pts for p in c):
            out += struct.pack('>h', p[axis] - at)
            at = p[axis]
    return out + b'\0' * (-len(out) % 4)


def build(path):
    codes = sorted(ICONS)
    glyphs = [b''] + [glyph(ICONS[c]) for c in codes]
    loca, at = [0], 0
    for g in glyphs:
        at += len(g)
        loca.append(at)
    n = len(glyphs)
    longest = max(sum(len(c) for c in i) for i in ICONS.values())
    groups = b''.join(struct.pack('>III', c, c, i + 1) for i, c in enumerate(codes))
    name = 'Crepuscolo Icons'.encode('utf-16-be')
    tables = {
        b'OS/2': struct.pack('>HhHHHhhhhhhhhhhh10sIIII4sHHHhhhHH', 3, UPM, 400, 5, 0, *[0] * 11, b'\0' * 10, 0, 0, 0, 0, b'CREP', 64, codes[0], codes[-1], UPM, 0, 0, UPM, 0)
        + struct.pack('>IIhhHHH', 0, 0, 0, 0, 0, 32, 1),
        b'cmap': struct.pack('>HHHHI', 0, 1, 3, 10, 12) + struct.pack('>HHIII', 12, 0, 16 + len(groups), 0, len(codes)) + groups,
        b'glyf': b''.join(glyphs),
        b'head': struct.pack('>IIIIHHQQhhhhHHhhh', 0x10000, 0x10000, 0, 0x5F0F3CF5, 0, UPM, 0, 0, 0, 0, UPM, UPM, 0, 8, 2, 1, 0),
        b'hhea': struct.pack('>IhhhHhhhhhhhhhhhH', 0x10000, UPM, 0, 0, UPM, 0, 0, UPM, 1, 0, 0, 0, 0, 0, 0, 0, n),
        b'hmtx': struct.pack('>Hh', UPM, 0) * n,
        b'loca': b''.join(struct.pack('>I', o) for o in loca),
        b'maxp': struct.pack('>IHHHHHHHHHHHHHH', 0x10000, n, longest, 8, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0),
        b'name': struct.pack('>HHH', 0, 1, 18) + struct.pack('>HHHHHH', 3, 1, 0x409, 1, len(name), 0) + name,
        b'post': struct.pack('>IIhhIIIII', 0x30000, 0, 0, 0, 1, 0, 0, 0, 0),
    }
    power = 1
    while power * 2 <= len(tables):
        power *= 2
    head = struct.pack('>IHHHH', 0x10000, len(tables), power * 16, power.bit_length() - 1, len(tables) * 16 - power * 16)
    at, records, body = len(head) + 16 * len(tables), b'', b''
    for tag, data in sorted(tables.items()):
        padded = data + b'\0' * (-len(data) % 4)
        total = sum(struct.unpack(f'>{len(padded) // 4}I', padded)) & 0xFFFFFFFF
        records += struct.pack('>4sIII', tag, total, at + len(body), len(data))
        body += padded
    with open(path, 'wb') as f:
        f.write(head + records + body)


build(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'own-icons.ttf'))
