"""把 manual-gif.ps1 拍的幾張圖接成示範 GIF：畫上滑鼠指標、移動與按下的樣子。

用法：python tools/manual-gif.py zh|en  -> target/gif/demo-<語言>.gif
"""
import json
import sys
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
WIDTH = 960
# 指標的外形（左上角是尖端）。
ARROW = [(0, 0), (0, 17), (4, 13), (7, 20), (10, 19), (7, 12), (12, 12)]
MOVE_STEPS = 6
MOVE_MS = 60


def pointer_on(image, at, ring):
    out = image.copy()
    draw = ImageDraw.Draw(out, "RGBA")
    x, y = at
    if ring:
        draw.ellipse((x - 16, y - 16, x + 16, y + 16), fill=(31, 102, 216, 60), outline=(31, 102, 216, 255), width=2)
    draw.polygon([(x + dx, y + dy) for dx, dy in ARROW], fill=(255, 255, 255, 255), outline=(0, 0, 0, 255))
    return out


def main():
    lang = sys.argv[1]
    folder = ROOT / "target" / "gif" / lang
    frames = json.loads((folder / "frames.json").read_text(encoding="ascii"))
    images, delays = [], []
    last_image, last_at = None, None
    for frame in frames:
        image = Image.open(folder / frame["file"]).convert("RGB")
        # 視窗外框裁掉，縮到固定寬度；座標是邏輯像素。
        scale = frame["dpi"] / 96.0
        edge = round(7 * scale)
        image = image.crop((edge, 0, image.width - edge, image.height - edge))
        ratio = WIDTH / image.width
        image = image.resize((WIDTH, round(image.height * ratio)), Image.LANCZOS)
        at = ((frame["pointer"][0] * scale - edge) * ratio, frame["pointer"][1] * scale * ratio)
        if last_image is not None and at != last_at:
            for step in range(1, MOVE_STEPS + 1):
                t = step / MOVE_STEPS
                t = t * t * (3 - 2 * t)
                point = (last_at[0] + (at[0] - last_at[0]) * t, last_at[1] + (at[1] - last_at[1]) * t)
                images.append(pointer_on(last_image, point, False))
                delays.append(MOVE_MS)
        if frame["click"]:
            images.append(pointer_on(last_image, at, True))
            delays.append(250)
        images.append(pointer_on(image, at, False))
        delays.append(frame["ms"])
        last_image, last_at = image, at
    palette = [frame.quantize(colors=255, method=Image.Quantize.MAXCOVERAGE, dither=Image.Dither.NONE) for frame in images]
    out = ROOT / "target" / "gif" / f"demo-{lang}.gif"
    palette[0].save(out, save_all=True, append_images=palette[1:], duration=delays, loop=0, optimize=True)
    print(f"{out}  {out.stat().st_size / 1024 / 1024:.2f} MB  {sum(delays) / 1000:.1f} s  {len(images)} frames")


if __name__ == "__main__":
    main()
