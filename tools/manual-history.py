"""手冊截圖用：在截圖用的設定資料夾寫一天份的假長期紀錄（示範資料）。

用法：python tools/manual-history.py <設定資料夾> [zh|en]
情境：開著 → 電腦睡眠（中間短暫醒來幾次）→ 開著 → 暫停紀錄 → 開著 → 電腦關機 → 開著
→ TM 沒開 → 開著到現在。「電腦關機」要配 manual-patched-exe.py 的假開關機事件。
"""
import json
import math
import random
import sys
import time
from pathlib import Path

MINUTE = 60_000
DAY = 86_400_000


def record(at, level, **extra):
    wave = math.sin(at / (MINUTE * 47))
    cpu = max(2.0, level + 14 * wave + random.uniform(-6, 9))
    base = {
        "at_ms": at,
        "samples": 60,
        "covered_ms": MINUTE,
        "cpu_percent": round(cpu, 1),
        "memory_in_use_bytes": (13 + 3 * wave) * 1024**3,
        "disk_read_bytes_per_second": cpu * 90_000,
        "disk_write_bytes_per_second": cpu * 40_000,
        "network_send_bits_per_second": cpu * 60_000,
        "network_receive_bits_per_second": cpu * 300_000,
        "gpu_percent": round(cpu / 2, 1),
        "top_cpu": [
            {"name": "Google Chrome", "value": round(cpu * 0.4, 1)},
            {"name": "Visual Studio Code", "value": round(cpu * 0.2, 1)},
        ],
        "top_memory": [{"name": "ComfyUI", "value": 2.4 * 1024**3}],
        "top_disk": [
            {"name": "Visual Studio Code", "value": cpu * 70_000},
            {"name": "Google Chrome", "value": cpu * 40_000},
            {"name": "LM Studio", "value": cpu * 15_000},
        ],
        "top_network": [
            {"name": "Google Chrome", "value": cpu * 240_000},
            {"name": "LINE", "value": cpu * 70_000},
            {"name": "Microsoft Edge", "value": cpu * 30_000},
        ],
        "top_gpu": [
            {"name": "ComfyUI", "value": round(cpu * 0.35, 1)},
            {"name": "Google Chrome", "value": round(cpu * 0.1, 1)},
        ],
    }
    base.update(extra)
    return base


def main():
    random.seed(7)
    folder = Path(sys.argv[1]) / "history"
    folder.mkdir(parents=True, exist_ok=True)
    now = int(time.time() * 1000) // MINUTE * MINUTE
    hour = 60 * MINUTE
    rows = []

    def span(start, end, level):
        for at in range(start, end, MINUTE):
            rows.append(record(at, level))

    span(now - 24 * hour, now - 19 * hour, 34)
    # 睡眠：醒來 10 秒記一筆，slept_ms 是這一筆之前睡了多久。
    last = now - 19 * hour
    for back in (17.5, 16.0, 14.5):
        at = now - int(back * hour)
        rows.append(record(at, 6, covered_ms=10_000, samples=10, slept_ms=at - last - MINUTE))
        last = at
    wake = now - 13 * hour
    rows.append(record(wake, 18, slept_ms=wake - last - MINUTE))
    span(wake + MINUTE, now - 11 * hour, 28)
    paused = [now - 11 * hour, now - int(9.5 * hour)]
    span(paused[1], now - 8 * hour, 31)
    # 關機後開機。
    rows.append(record(now - 5 * hour, 20, started=True, boot_ms=now - 5 * hour))
    span(now - 5 * hour + MINUTE, now - int(3.5 * hour), 36)
    rows.append(record(now - 2 * hour, 22, started=True, boot_ms=now - 5 * hour))
    span(now - 2 * hour + MINUTE, now - 31 * MINUTE, 40)

    english = sys.argv[2:] == ["en"]
    (folder / "pauses.jsonl").write_text(f"[{paused[0]},{paused[1]}]\n", encoding="utf-8", newline="\n")

    # 過去的提醒：清單與圖上的記號用。
    alerts = [
        (now - int(9.2 * hour), "記憶體不足：已使用 92%，已超過 30 秒。占最多：llama.cpp 伺服器 4.5 GB、ComfyUI 2.6 GB"),
        (now - 4 * hour, "CPU 使用率 93%，已超過 30 秒"),
        (now - 90 * MINUTE, "llama.cpp 伺服器（PID 1056）使用記憶體 4.6 GB，已超過 30 秒"),
    ]
    if english:
        lines = [
            "Low memory: 92% in use for over 30 seconds. Top processes: llama.cpp server 4.5 GB, ComfyUI 2.6 GB",
            "CPU at 93% for over 30 seconds",
            "llama.cpp server (PID 1056) using 4.6 GB of memory for over 30 seconds",
        ]
        alerts = [(at, line) for (at, _), line in zip(alerts, lines)]
    text = "".join(json.dumps({"at_ms": at, "text": line}, ensure_ascii=False) + "\n" for at, line in alerts)
    (folder / "alerts.jsonl").write_text(text, encoding="utf-8", newline="\n")

    days = {}
    for row in rows:
        days.setdefault(row["at_ms"] // DAY, []).append(row)
    for day, lines in days.items():
        text = "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in lines)
        (folder / f"day-{day}.jsonl").write_text(text, encoding="utf-8", newline="\n")
    print(f"{len(rows)} records -> {folder}")


if __name__ == "__main__":
    main()
