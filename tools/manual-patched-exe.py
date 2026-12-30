"""手冊截圖用：示範模式做不出「電腦關機」與「顯示卡休眠中」兩個畫面，畫面上的
安裝位置與設定資料夾也會是開發機的真實路徑。

把原始碼複製到 target/tmp/patched-src（工作區的 crates/ 不動），只改示範資料：
顯示卡改成休眠中的獨立顯示卡、長時間圖套一份假的開關機事件、路徑改成一般安裝的樣子、版號寫成手冊那一版，
編出
target/manual-shots/tm-patched.exe。這個執行檔只拿來截圖。
"""
import os
import re
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "target" / "tmp" / "patched-src"
MANUAL_VERSION = "1.1.2"


def patch(path, old, new):
    text = path.read_text(encoding="utf-8").replace("\r\n", "\n")
    assert text.count(old) == 1, (path.name, old, text.count(old))
    path.write_text(text.replace(old, new), encoding="utf-8", newline="\n")


def main():
    shutil.rmtree(SRC, ignore_errors=True)
    SRC.mkdir(parents=True)
    for name in ("Cargo.toml", "Cargo.lock"):
        shutil.copy2(ROOT / name, SRC / name)
    for name in (".cargo", "assets", "crates", "third_party", "agent", "docs"):
        if (ROOT / name).is_dir():
            shutil.copytree(ROOT / name, SRC / name)

    # 版號出版時才改；截圖裡的「關於」要先寫手冊那一版。
    for name, pattern in (("Cargo.toml", r'(?m)^(version = ")[^"]+(")'),
                          ("Cargo.lock", r'(name = "tm-[a-z-]+"\nversion = ")[^"]+(")')):
        path = SRC / name
        text = path.read_text(encoding="utf-8").replace("\r\n", "\n")
        text, count = re.subn(pattern, rf"\g<1>{MANUAL_VERSION}\g<2>", text)
        assert count, name
        path.write_text(text, encoding="utf-8", newline="\n")

    demo = SRC / "crates" / "tm-app" / "src" / "demo.rs"
    patch(demo, "integrated: Reading::Value(gpu),", "integrated: Reading::Value(false),")
    patch(demo, "        let mut list = Vec::with_capacity(engines.len());\n",
          "        let asleep = name == \"GPU 0\";\n        let load = if asleep { 0.0 } else { load };\n"
          "        let mut list = Vec::with_capacity(engines.len());\n")
    patch(demo, "asleep: false,\n            temperature_c: if gpu {",
          "asleep,\n            temperature_c: if asleep {\n                Reading::Unsupported\n            } else if gpu {")
    patch(demo, "\"AMD Radeon 8060S Graphics\",", "\"NVIDIA GeForce RTX 4070 Laptop GPU\",")
    # 「為什麼慢」那一行：示範資料的記憶體不會不夠，設了這個變數才假裝快滿。
    patch(demo, "let memory_percent = self.memory.next(&mut self.random);",
          "let memory_percent = self.memory.next(&mut self.random);\n"
          "        let memory_percent = if std::env::var_os(\"TM_SHOT_FULL_MEMORY\").is_some() {\n"
          "            94.0\n        } else {\n            memory_percent\n        };")
    # 電池：示範資料只有放電。最後一分鐘裡放一段充電，圖上兩種顏色都看得到；拍的時候是放電。
    patch(demo, "let left = 72.0 - (self.ticks % 600) as f32 / 60.0;",
          "let charging = (1755..1785).contains(&self.ticks);\n"
          "        let left = 71.5 - self.ticks.saturating_sub(1785) as f32 / 60.0;")
    patch(demo, "flag: 1,", "flag: if charging { 9 } else { 1 },")
    patch(demo, "ac_line: 0,", "ac_line: u8::from(charging),")
    patch(demo, "rate: -(drain as i32),",
          "rate: if charging {\n                    drain as i32 * 2\n                } else {\n"
          "                    -(drain as i32)\n                },")
    views = SRC / "crates" / "tm-app" / "src" / "views"
    patch(views / "mod.rs",
          """program_dir: std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
                .unwrap_or_default(),""",
          'program_dir: PathBuf::from(r"C:\\Users\\demo\\AppData\\Local\\Programs\\TaskManagerTm"),')
    patch(views / "about.rs", "|folder| folder.display().to_string(),",
          '|_| r"C:\\Users\\demo\\AppData\\Local\\TaskManagerTm".to_owned(),')
    view = SRC / "crates" / "tm-app" / "src" / "views" / "longview.rs"
    patch(view, "                timeline.apply_power(tm_win::power_log::read());\n            }\n",
          """                timeline.apply_power(tm_win::power_log::read());
            } else {
                use tm_core::timeline::{Power, PowerLog};
                let hour = 3_600_000;
                timeline.apply_power(&PowerLog {
                    since_ms: Some(now - 48 * hour),
                    events: vec![
                        (now - 8 * hour, Power::Down),
                        (now - 5 * hour, Power::Boot { fast: false }),
                    ],
                });
            }
""")

    env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "target" / "tmp" / "patched-target"))
    cargo = shutil.which("cargo") or str(Path.home() / ".cargo" / "bin" / "cargo.exe")
    subprocess.run([cargo, "build", "--release", "--locked", "-p", "tm-app", "-j", "8"],
                   cwd=SRC, env=env, check=True)
    out = ROOT / "target" / "manual-shots"
    out.mkdir(parents=True, exist_ok=True)
    shutil.copy2(ROOT / "target" / "tmp" / "patched-target" / "release" / "tm.exe", out / "tm-patched.exe")


if __name__ == "__main__":
    main()
