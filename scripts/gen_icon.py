"""生成应用图标（纯标准库，不需要第三方依赖）。

用法：python scripts/gen_icon.py
输出：apps/creator/src-tauri/icons/{icon.png,icon.ico}
      apps/receiver/src-tauri/icons/{icon.png,icon.ico}
"""
import struct
import zlib
from pathlib import Path

SIZE = 256
INDIGO = (99, 102, 241)
MINT = (16, 185, 129)
WHITE = (255, 255, 255)


def rounded_rect(x, y, x0, y0, x1, y1, radius):
    if x < x0 or x > x1 or y < y0 or y > y1:
        return False
    cx = min(max(x, x0 + radius), x1 - radius)
    cy = min(max(y, y0 + radius), y1 - radius)
    return (x - cx) ** 2 + (y - cy) ** 2 <= radius ** 2


def inside_check(x, y, scale):
    """一个粗线条的对勾。"""
    thickness = 14 * scale
    # 短线段：从 (0.30, 0.52) 到 (0.45, 0.67)
    # 长线段：从 (0.45, 0.67) 到 (0.72, 0.36)
    segments = [
        ((0.30, 0.52), (0.45, 0.67)),
        ((0.45, 0.67), (0.72, 0.36)),
    ]
    for (ax, ay), (bx, by) in segments:
        ax, ay, bx, by = ax * SIZE, ay * SIZE, bx * SIZE, by * SIZE
        dx, dy = bx - ax, by - ay
        length_sq = dx * dx + dy * dy
        t = ((x - ax) * dx + (y - ay) * dy) / length_sq
        t = max(0.0, min(1.0, t))
        px, py = ax + t * dx, ay + t * dy
        if (x - px) ** 2 + (y - py) ** 2 <= (thickness / 2) ** 2:
            return True
    return False


def render(accent):
    rows = []
    for y in range(SIZE):
        row = bytearray([0])
        for x in range(SIZE):
            if not rounded_rect(x, y, 8, 8, SIZE - 9, SIZE - 9, 56):
                row += bytes((0, 0, 0, 0))
                continue
            if inside_check(x, y, 1.0):
                row += bytes(WHITE + (255,))
            else:
                # 从靛蓝到强调色的柔和渐变
                ratio = (x + y) / (2 * SIZE)
                color = tuple(int(INDIGO[i] * (1 - ratio) + accent[i] * ratio) for i in range(3))
                row += bytes(color + (255,))
        rows.append(bytes(row))
    return b"".join(rows)


def png_bytes(raw):
    def chunk(tag, data):
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    header = struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def ico_bytes(png):
    header = struct.pack("<HHH", 0, 1, 1)
    entry = struct.pack("<BBBBHHII", 0, 0, 0, 0, 1, 32, len(png), 22)
    return header + entry + png


def main():
    for app, accent in (("creator", MINT), ("receiver", MINT)):
        target = Path("apps") / app / "src-tauri" / "icons"
        target.mkdir(parents=True, exist_ok=True)
        png = png_bytes(render(accent))
        (target / "icon.png").write_bytes(png)
        (target / "icon.ico").write_bytes(ico_bytes(png))
        print(f"wrote {target}")


if __name__ == "__main__":
    main()
