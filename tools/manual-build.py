"""產生 docs/安裝與使用說明.html。

先跑 tools/manual-shots.ps1（圖在 target/manual-shots/），再跑：
    python tools/manual-build.py
圖片裁掉視窗外的框、蓋掉本機路徑、轉成無損 WebP、用 base64 內嵌。

範本裡一張圖寫成：<!--fig:名稱|裁切|框|替代文字|說明-->
裁切是 x,y,寬,高（原圖的像素），- 表示整張；框可以多個，用 ; 分開，- 表示沒有。
"""
import base64
import html
import io
import re
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SHOTS = ROOT / "target" / "manual-shots"
TEMPLATE = ROOT / "tools" / "manual-template.html"
OUT = ROOT / "docs" / "安裝與使用說明.html"

# 主視窗左右與底下的框（125% 縮放）。
FRAME = 9
def load(name):
    return Image.open(SHOTS / f"{name}.png").convert("RGB")


def numbers(text):
    return [int(v) for v in text.split(",")]


def figure(match):
    name, crop, marks, alt, caption = match.group(1).split("|")
    image = load(name)
    if crop == "-":
        # 小視窗照原樣，主視窗拿掉框。
        box = (FRAME, 0, image.width - FRAME, image.height - FRAME) if image.width > 1000 else (0, 0) + image.size
        x, y, w, h = box[0], box[1], box[2] - box[0], box[3] - box[1]
    else:
        x, y, w, h = numbers(crop)
    if x + w > image.width or y + h > image.height:
        raise SystemExit(f"{name}: crop {x},{y},{w},{h} is outside {image.size}")
    image = image.crop((x, y, x + w, y + h))
    buffer = io.BytesIO()
    image.save(buffer, "WEBP", lossless=True, quality=100, method=6)
    uri = "data:image/webp;base64," + base64.b64encode(buffer.getvalue()).decode("ascii")

    overlays = ""
    boxes = [] if marks == "-" else marks.split(";")
    for number, mark in enumerate(boxes, 1):
        # 「x,y,w,h」後面可加一個字母，指定編號放哪一邊（l r t b），免得蓋到字。
        side = mark[-1] if mark[-1] in "lrtb" else ""
        mx, my, mw, mh = numbers(mark.rstrip("lrtb"))
        if mx < x or my < y or mx + mw > x + w or my + mh > y + h:
            raise SystemExit(f"{name}: mark {mark} is outside the crop")
        badge = f"<i>{number}</i>" if len(boxes) > 1 else ""
        overlays += (
            f'<span class="mark {side}" style="left:{(mx - x) / w:.2%};top:{(my - y) / h:.2%};'
            f'width:{mw / w:.2%};height:{mh / h:.2%}" aria-hidden="true">{badge}</span>'
        )
    # 畫面是 125% 縮放截的，最寬顯示到原本大小。
    out = (
        f'<figure><div class="shot" style="max-width:{round(w * 0.8)}px">'
        f'<button type="button" class="zoom" aria-label="放大圖片">'
        f'<img src="{uri}" width="{w}" height="{h}" alt="{html.escape(alt)}"></button>'
        f"{overlays}</div>"
    )
    if caption:
        out += f"<figcaption>{caption}</figcaption>"
    return out + "</figure>"


def main():
    text = TEMPLATE.read_text(encoding="utf-8")
    text = re.sub(r"<!--fig:(.*?)-->", figure, text)
    ids = set(re.findall(r'\bid="([^"]+)"', text))
    broken = sorted(set(re.findall(r'href="#([^"]+)"', text)) - ids)
    if broken or "new" not in ids:
        raise SystemExit(f"broken anchors: {broken}; has #new: {'new' in ids}")
    OUT.parent.mkdir(exist_ok=True)
    OUT.write_text(text, encoding="utf-8", newline="\n")
    print(f"{OUT}  {OUT.stat().st_size / 1024 / 1024:.2f} MB")


if __name__ == "__main__":
    main()
