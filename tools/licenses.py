"""由 cargo-about 的 JSON 排出授權頁。由 tools/licenses.ps1 呼叫，不要單獨跑。

用法：python tools/licenses.py <about.json> <輸出.html>

授權全文用每個套件自己附的檔案（LICENSE、COPYING、NOTICE 等，作者的版權聲明在裡面）。
套件沒附檔案的，用 tools/licenses/upstream/ 裡從它的專案網站抓回來的那一份；連專案都沒有的才放
標準全文，並列出名稱、作者與專案網址。清單也印在畫面上。
"""
import html
import json
import re
import sys
from pathlib import Path

NAMES = re.compile(r"^(licen[cs]e|copying|copyright|notice|unlicense|authors$|authors\.)", re.IGNORECASE)
# 名稱像授權檔、其實是程式或測試資料的不收。
NOT_TEXT = {".rs", ".py", ".sh", ".toml", ".json", ".png", ".svg", ".ttf", ".h", ".c"}

ROOT = Path(__file__).resolve().parent.parent
UPSTREAM = ROOT / "tools" / "licenses" / "upstream"
# 發佈的套件裡沒有授權檔、但專案裡有的：套件 -> upstream 的檔名。
FROM_PROJECT = {
    "accesskit": "accesskit",
    "accesskit_consumer": "accesskit",
    "accesskit_windows": "accesskit",
    "gpui-kit": "gpui-kit",
    "gpui-kit-assets": "gpui-kit",
    "lyon_geom": "lyon",
    "lyon_path": "lyon",
    "profiling": "profiling",
    "profiling-procmacros": "profiling",
    "rust-i18n-macro": "rust-i18n",
    "rust-i18n-support": "rust-i18n",
    "seahash": "seahash",
    "svg_fmt": "rust_debug",
    "taffy": "taffy",
}

HEAD = """<!DOCTYPE html>
<html lang="zh-Hant">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>工作管理員 TM：使用的套件與授權</title>
<style>
:root{color-scheme:light dark}
body{font:15px/1.7 "Segoe UI","Microsoft JhengHei",sans-serif;max-width:960px;margin:0 auto;padding:24px 20px 60px;overflow-wrap:anywhere}
h1{font-size:24px}
h2{font-size:19px;margin-top:40px;border-bottom:2px solid #1fb5a8;padding-bottom:4px}
h3{font-size:16px;margin-top:28px}
table{border-collapse:collapse;width:100%}
th,td{border:1px solid #9aa;padding:3px 8px;text-align:left;vertical-align:top}
pre{white-space:pre-wrap;font:12.5px/1.5 Consolas,monospace;border:1px solid #9aa;border-radius:6px;padding:10px}
</style>
</head>
<body>
<h1>工作管理員 TM：使用的套件與授權</h1>
<p>工作管理員 TM 本身的授權是 MIT，發行者 Edward。下面是編進 Windows 版程式的開放原始碼套件，以及它們的授權全文。套件都照原樣使用、沒有修改；每一個版本的原始碼都可以從清單裡的網址下載。</p>
"""


def esc(text):
    return html.escape(text, quote=False)


def own_files(package):
    """套件自己附的授權檔：[(相對路徑, 內文)]。"""
    root = Path(package["manifest_path"]).parent
    # `.licenses` 資料夾裡是從更早的作者繼承來的授權，檔名不一定像授權檔。
    found = {p for p in root.rglob("*")
             if p.is_file() and (NAMES.match(p.name) or p.parent.name in {".licenses", "LICENSES"})}
    if package.get("license_file"):
        found.add(root / package["license_file"])
    files = []
    for path in sorted(found):
        if path.suffix.lower() in NOT_TEXT:
            continue
        text = path.read_text(encoding="utf-8", errors="replace").replace("\r", "").strip("\n")
        if text:
            files.append((path.relative_to(root).as_posix() if path.is_relative_to(root) else path.name, text))
    if package["name"] in FROM_PROJECT:
        files.append(("LICENSE", upstream(FROM_PROJECT[package["name"]])))
    return files


def upstream(name):
    return (UPSTREAM / f"{name}.txt").read_text(encoding="utf-8").strip("\n")


# 每種授權全文裡一定有的字樣，用來看套件附的檔案是不是它宣告的那一種。
PHRASES = {
    "MIT": "permission is hereby granted, free of charge",
    "MIT-0": "permission is hereby granted, free of charge",
    "Apache-2.0": "apache license",
    "BSD-2-Clause": "redistribution and use in source and binary forms",
    "BSD-3-Clause": "redistribution and use in source and binary forms",
    "ISC": "permission to use, copy, modify",
    "0BSD": "permission to use, copy, modify",
    "Zlib": "provided 'as-is'",
    "MPL-2.0": "mozilla public license",
    "Unicode-3.0": "unicode license",
    "Unicode-DFS-2016": "unicode, inc",
    "BSL-1.0": "boost software license",
    "CC0-1.0": "cc0 1.0",
}


def carries(files, license_id):
    phrase = PHRASES.get(license_id, license_id.lower())
    return any(phrase in " ".join(text.split()).lower() for _, text in files)


def has_license_text(files, expression, ids):
    """套件附的檔案裡有沒有它的授權全文。只有別人的授權（例如圖示庫）不算。"""
    if all(carries(files, i) for i in ids):
        return True
    if " AND " in expression:
        return False
    return any(carries(files, i) for i in re.findall(r"[A-Za-z0-9.-]+", expression) if i in PHRASES)


def main():
    about = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    crates = sorted(about["crates"], key=lambda c: (c["package"]["name"], c["package"]["version"]))
    # 套件沒附檔案時用的標準全文，照 cargo-about 替它選的授權。
    standard = {}
    chosen = {}
    for entry in about["licenses"]:
        for used in entry["used_by"]:
            key = (used["crate"]["name"], used["crate"]["version"])
            chosen.setdefault(key, []).append(entry["id"])
        if not entry.get("source_path"):
            standard[entry["id"]] = entry["text"]

    own = (ROOT / "LICENSE").read_text(encoding="utf-8").strip("\n")
    out = [HEAD, f"\n<h2>工作管理員 TM</h2>\n<pre>{esc(own)}</pre>\n", "\n<h2>套件清單</h2>\n<table>\n<tr><th>套件</th><th>版本</th><th>授權</th><th>原始碼</th></tr>\n"]
    texts = {}
    missing = []
    for crate in crates:
        package = crate["package"]
        name, version = package["name"], package["version"]
        out.append(f"<tr><td>{esc(name)}</td><td>{esc(version)}</td><td>{esc(crate['license'])}</td>"
                   f"<td>https://crates.io/crates/{esc(name)}/{esc(version)}</td></tr>\n")
        files = own_files(package)
        for _, text in files:
            key = " ".join(text.split())
            texts.setdefault(key, [text, []])[1].append(f"{name} {version}")
        if not has_license_text(files, crate["license"], chosen[(name, version)]):
            missing.append(package)
    out.append("</table>\n\n<h2>套件自己附的授權檔</h2>\n")
    for text, users in texts.values():
        users = list(dict.fromkeys(users))
        out.append(f"<h3>{esc('、'.join(users))}</h3>\n<pre>{esc(text)}</pre>\n")

    out.append("\n<h2>參考的資料</h2>\n<p>讀取程式清單用的資料結構位置，參考 System Informer 的 phnt 標頭"
               "（https://github.com/winsiderss/phnt）。</p>\n"
               f"<pre>{esc(upstream('phnt'))}</pre>\n")

    out.append("\n<h2>沒有附授權檔的套件</h2>\n<p>下面這些套件和它們的專案都沒有附授權全文，只宣告了授權。"
               "列出作者與專案網址，授權全文用標準版本（在表格之後）。</p>\n"
               "<table>\n<tr><th>套件</th><th>版本</th><th>授權</th><th>作者</th><th>專案網址</th></tr>\n")
    needed = []
    for package in missing:
        name, version = package["name"], package["version"]
        ids = chosen[(name, version)]
        needed += ids
        # 作者欄的信箱不用再貼一次。
        authors = "、".join(re.sub(r"\s*<[^>]*>", "", a) for a in package.get("authors") or []) or f"{name} 的貢獻者"
        url = package.get("repository") or package.get("homepage") or f"https://crates.io/crates/{name}"
        out.append(f"<tr><td>{esc(name)}</td><td>{esc(version)}</td><td>{esc(' AND '.join(ids))}</td>"
                   f"<td>{esc(authors)}</td><td>{esc(url)}</td></tr>\n")
    out.append("</table>\n")
    for license_id in dict.fromkeys(needed):
        text = standard.get(license_id)
        if text is None:
            # 同一種授權 cargo-about 只拿到別的套件的檔案：沒有標準全文可放，停下來處理。
            sys.exit(f"沒有 {license_id} 的標準全文，請看是哪個套件並另外處理")
        # 標準全文的版權列是空格，著作權人看上面那張表的作者。
        text = text.replace("<year> <copyright holders>", "各套件的作者（見上表）")
        out.append(f"<h3>標準全文：{esc(license_id)}</h3>\n<pre>{esc(text)}</pre>\n")
    out.append("<!--MARKS-->\n</body>\n</html>\n")
    Path(sys.argv[2]).write_text("".join(out), encoding="utf-8", newline="\n")

    print(f"packages: {len(crates)}; without their own licence file: {len(missing)}")
    for package in missing:
        print(f"  {package['name']} {package['version']} {package.get('license')}")


if __name__ == "__main__":
    main()
