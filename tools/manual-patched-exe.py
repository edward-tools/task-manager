"""手冊截圖用：示範模式做不出「電腦關機」與「顯示卡休眠中」兩個畫面，畫面上的
安裝位置與設定資料夾也會是開發機的真實路徑。

把原始碼複製到 target/tmp/patched-src（工作區的 crates/ 不動），只改示範資料與視窗位置：
視窗一律開在所有螢幕外、不啟用、沒有工作列按鈕與系統匣圖示，時間到自己結束；
顯示卡改成休眠中的獨立顯示卡、長時間圖套一份假的開關機事件、路徑改成一般安裝的樣子、版號寫成手冊那一版。
編出 target/manual-shots/tm-patched.exe。這個執行檔只拿來截圖。

用法：python tools/manual-patched-exe.py [--source <原始碼根目錄>]
"""
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "target" / "tmp" / "patched-src"
MANUAL_VERSION = re.search(
    r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.M
)[1]


def patch(path, old, new):
    text = path.read_text(encoding="utf-8").replace("\r\n", "\n")
    assert text.count(old) == 1, (path.name, old, text.count(old))
    path.write_text(text.replace(old, new), encoding="utf-8", newline="\n")


def offscreen(src):
    """截圖不能出現在使用者的畫面上：視窗移到螢幕外、不啟用、不上工作列。"""
    app = src / "crates" / "tm-app" / "src"
    patch(app / "lib.rs", """                ..TitleBar::window_options()
            };
""", """                ..TitleBar::window_options()
            };
            let mut window_options = window_options;
            window_options.kind = WindowKind::PopUp;
            window_options.focus = false;
            window_options.show = false;
            let life = std::env::var("TM_LIFETIME").ok().and_then(|v| v.parse().ok());
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(life.unwrap_or(150)));
                std::process::exit(3);
            });
""")
    patch(app / "lib.rs", "                        attach_tray(&mut main, folder.as_deref(), window, cx);\n",
          "                        let _ = &folder;\n                        tm_win::window::keep_on_screen(native);\n")
    patch(app / "views" / "mini.rs", "            focus: false,\n            is_minimizable: false,\n",
          "            focus: false,\n            show: false,\n            kind: WindowKind::PopUp,\n"
          "            is_minimizable: false,\n")
    # 沒有顯示過的視窗不會套用建立時給的大小：小視窗自己再設一次。
    patch(app / "views" / "mini.rs",
          "                    tm_win::window::keep_on_screen(native);\n                    if pinned {\n",
          "                    tm_win::window::keep_on_screen(native);\n"
          "                    tm_win::window::shot_size(\n"
          "                        native,\n"
          "                        f32::from(bounds.size.width),\n"
          "                        f32::from(bounds.size.height),\n"
          "                    );\n"
          "                    if pinned {\n")
    window = src / "crates" / "tm-win" / "src" / "window.rs"
    window.write_text(window.read_text(encoding="utf-8") + """
pub fn shot_size(window: isize, width: f32, height: f32) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetDpiForWindow(window: isize) -> u32;
    }
    // SAFETY: 只查詢與調整自己的視窗。
    unsafe {
        let scale = GetDpiForWindow(window) as f32 / 96.0;
        let _ = SetWindowPos(
            handle(window),
            None,
            0,
            0,
            (width * scale) as i32,
            (height * scale) as i32,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}
""", encoding="utf-8", newline="\n")
    # keep_on_screen 改成反過來：放到螢幕外（不改大小），順便顯示出來。
    patch(src / "crates" / "tm-win" / "src" / "window.rs",
          "pub fn keep_on_screen(window: isize) {\n    let window = handle(window);\n",
          """pub fn keep_on_screen(window: isize) {
    let window = handle(window);
    // SAFETY: 只移動自己的視窗。
    let _ = unsafe {
        SetWindowPos(
            window,
            Some(HWND_NOTOPMOST),
            20_000,
            0,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE | windows::Win32::UI::WindowsAndMessaging::SWP_SHOWWINDOW,
        )
    };
    if !window.is_invalid() {
        return;
    }
""")


def sample_ai(src):
    """示範資料不開 AI 管道；畫面照實際使用時的樣子寫。"""
    ai = src / "crates" / "tm-app" / "src" / "views" / "ai.rs"
    patch(ai, "AiState::Unavailable => t!(app::ai::demo),", "AiState::Unavailable => t!(app::ai::serving),")
    patch(ai, "AiState::Unavailable => t!(app::ai::unavailable_text).to_owned(),",
          "AiState::Unavailable => t!(app::ai::serving_text).to_owned(),")
    patch(ai, "if lang == Lang::En && program_dir.join(GUIDE[0]).join(GUIDE_EN).is_file() {",
          "if lang == Lang::En && !program_dir.as_os_str().is_empty() {")


def sample_admin(src):
    """示範資料沒有提權小程式：設了 TM_SHOT_ADMIN 才畫出「目前有系統管理員權限」那一行。"""
    ai = src / "crates" / "tm-app" / "src" / "views" / "ai.rs"
    patch(ai, "if !self.elevated && self.backend.helper_active() {",
          "if std::env::var_os(\"TM_SHOT_ADMIN\").is_some() {")
    # TM_SHOT_ELEVATED：整個程式以系統管理員身分執行時的樣子。
    patch(src / "crates" / "tm-app" / "src" / "main.rs",
          "        elevated: tm_win::window::elevated(),\n",
          "        elevated: tm_win::window::elevated() || std::env::var_os(\"TM_SHOT_ELEVATED\").is_some(),\n")


def main():
    source = Path(sys.argv[sys.argv.index("--source") + 1]) if "--source" in sys.argv else ROOT
    shutil.rmtree(SRC, ignore_errors=True)
    SRC.mkdir(parents=True)
    for name in ("Cargo.toml", "Cargo.lock"):
        shutil.copy2(source / name, SRC / name)
    for name in (".cargo", "assets", "crates", "third_party", "agent", "docs"):
        if (source / name).is_dir():
            shutil.copytree(source / name, SRC / name)

    # 版號出版時才改；截圖裡的「關於」要先寫手冊那一版。
    for name, pattern in (("Cargo.toml", r'(?m)^(version = ")[^"]+(")'),
                          ("Cargo.lock", r'(name = "tm-[a-z-]+"\nversion = ")[^"]+(")')):
        path = SRC / name
        text = path.read_text(encoding="utf-8").replace("\r\n", "\n")
        text, count = re.subn(pattern, rf"\g<1>{MANUAL_VERSION}\g<2>", text)
        assert count, name
        path.write_text(text, encoding="utf-8", newline="\n")

    offscreen(SRC)
    sample_ai(SRC)
    sample_admin(SRC)

    demo = SRC / "crates" / "tm-app" / "src" / "demo.rs"
    patch(demo, "integrated: Reading::Value(gpu),", "integrated: Reading::Value(false),")
    patch(demo, "        let mut list = Vec::with_capacity(engines.len());\n",
          "        let load = if name.starts_with(\"GPU\")\n"
          "            && std::env::var_os(\"TM_DEMO_GPU\").is_some_and(|v| v == \"asleep\")\n"
          "        {\n            0.0\n        } else {\n            load\n        };\n"
          "        let mut list = Vec::with_capacity(engines.len());\n")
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
    # 示範資料沒有開關機紀錄：換成一份假的。
    patch(views / "longview.rs", "if real {\n                timeline.apply_power(power());\n            }\n",
          "let _ = (real, power);\n            timeline.apply_power(&{\n"
          "                use tm_core::timeline::{Power, PowerLog};\n                let hour = 3_600_000;\n"
          "                PowerLog {\n                    since_ms: Some(now - 48 * hour),\n"
          "                    events: vec![\n                        (now - 8 * hour, Power::Down),\n"
          "                        (now - 5 * hour, Power::Boot { fast: false }),\n"
          "                    ],\n                }\n            });\n")

    env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "target" / "tmp" / "patched-target"))
    cargo = shutil.which("cargo") or str(Path.home() / ".cargo" / "bin" / "cargo.exe")
    subprocess.run([cargo, "build", "--release", "--locked", "-p", "tm-app", "-j", "8"],
                   cwd=SRC, env=env, check=True)
    out = ROOT / "target" / "manual-shots"
    out.mkdir(parents=True, exist_ok=True)
    shutil.copy2(ROOT / "target" / "tmp" / "patched-target" / "release" / "tm.exe", out / "tm-patched.exe")


if __name__ == "__main__":
    main()
