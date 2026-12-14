#!/usr/bin/env python3
"""生成 Mole 的 AppIcon.icns。

不依赖 Pillow：直接写 PNG（zlib + struct），4x 超采样后降采样做抗锯齿。
图形是应用内同款「琥珀色圆角方块 + 小鼹鼠脸」。
"""

import os
import struct
import zlib
import sys
import math


def write_png(path, w, h, rgba):
    raw = b"".join(b"\x00" + bytes(rgba[y * w * 4:(y + 1) * w * 4]) for y in range(h))

    def chunk(tag, data):
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(raw, 9))
    png += chunk(b"IEND", b"")
    with open(path, "wb") as f:
        f.write(png)


def rounded_rect_sdf(x, y, cx, cy, hw, hh, r):
    dx = abs(x - cx) - (hw - r)
    dy = abs(y - cy) - (hh - r)
    ax, ay = max(dx, 0.0), max(dy, 0.0)
    return math.sqrt(ax * ax + ay * ay) + min(max(dx, dy), 0.0) - r


def lerp(a, b, t):
    return a + (b - a) * t


def render(size, ss=4):
    S = size * ss
    buf = [0.0] * (S * S * 4)

    # 画布内 6% 留白，符合 macOS 图标网格
    pad = S * 0.055
    cx = cy = S / 2.0
    hw = hh = (S - pad * 2) / 2.0
    radius = hw * 0.44

    top = (0xF8, 0xBC, 0x62)
    bottom = (0xDE, 0x86, 0x14)
    ink = (0x26, 0x1B, 0x0A)

    eye_r = S * 0.062
    nose_r = S * 0.075

    for py in range(S):
        for px in range(S):
            x, y = px + 0.5, py + 0.5

            # 背景圆角方块
            d = rounded_rect_sdf(x, y, cx, cy, hw, hh, radius)
            if d > 0:
                continue
            t = (y - (cy - hh)) / (hh * 2.0)
            t = max(0.0, min(1.0, t))
            r = lerp(top[0], bottom[0], t)
            g = lerp(top[1], bottom[1], t)
            b = lerp(top[2], bottom[2], t)

            # 顶部高光
            gloss = max(0.0, 1.0 - abs(t - 0.16) * 3.2) * 0.10
            r, g, b = r + (255 - r) * gloss, g + (255 - g) * gloss, b + (255 - b) * gloss

            # 脸
            for ex in (0.355, 0.645):
                dx = x - S * ex
                dy = y - S * 0.40
                if dx * dx + dy * dy < eye_r * eye_r:
                    r, g, b = ink

            dx = x - cx
            dy = y - S * 0.535
            if dx * dx + dy * dy < nose_r * nose_r:
                r, g, b = ink

            # 微笑
            sx, sy = x - cx, y - S * 0.50
            dist = math.sqrt(sx * sx + sy * sy)
            ang = math.degrees(math.atan2(sy, sx))
            if S * 0.145 < dist < S * 0.145 + S * 0.032 and 30 < ang < 150:
                r, g, b = ink

            i = (py * S + px) * 4
            buf[i] = r
            buf[i + 1] = g
            buf[i + 2] = b
            buf[i + 3] = 255.0

    # 降采样
    out = bytearray(size * size * 4)
    n = ss * ss
    for y in range(size):
        for x in range(size):
            acc = [0.0, 0.0, 0.0, 0.0]
            for dy in range(ss):
                for dx in range(ss):
                    i = ((y * ss + dy) * S + (x * ss + dx)) * 4
                    acc[0] += buf[i]
                    acc[1] += buf[i + 1]
                    acc[2] += buf[i + 2]
                    acc[3] += buf[i + 3]
            o = (y * size + x) * 4
            out[o] = int(acc[0] / n)
            out[o + 1] = int(acc[1] / n)
            out[o + 2] = int(acc[2] / n)
            out[o + 3] = int(acc[3] / n)
    return out


def main():
    out_dir = sys.argv[1] if len(sys.argv) > 1 else "."
    iconset = os.path.join(out_dir, "AppIcon.iconset")
    os.makedirs(iconset, exist_ok=True)

    variants = [
        (16, "icon_16x16.png"),
        (32, "icon_16x16@2x.png"),
        (32, "icon_32x32.png"),
        (64, "icon_32x32@2x.png"),
        (128, "icon_128x128.png"),
        (256, "icon_128x128@2x.png"),
        (256, "icon_256x256.png"),
        (512, "icon_256x256@2x.png"),
        (512, "icon_512x512.png"),
        (1024, "icon_512x512@2x.png"),
    ]

    cache = {}
    for size, name in variants:
        if size not in cache:
            cache[size] = render(size)
        write_png(os.path.join(iconset, name), size, size, cache[size])
        print("wrote", name)

    print("iconset:", iconset)


if __name__ == "__main__":
    main()
