//! 測試用的假檔案總管：把收到的參數一行一個寫到自己旁邊的 `<自己>.args`。
//! 沒有參數時只是開著（測「找正在執行的那個」），測試自己會結束它。
//! 版本資訊由測試蓋到複本上。

#![windows_subsystem = "windows"]

fn main() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if args.is_empty() {
        std::thread::sleep(std::time::Duration::from_secs(60));
        return;
    }
    let Ok(me) = std::env::current_exe() else {
        return;
    };
    // 先寫暫存名稱再改名，讀的人不會看到一半。
    let part = me.with_extension("part");
    if std::fs::write(&part, args.join("\n")).is_ok() {
        let _ = std::fs::rename(part, me.with_extension("args"));
    }
}
