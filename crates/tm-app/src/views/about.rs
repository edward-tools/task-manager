//! 設定頁最下面的「說明與關於」：使用說明（F1）、這一版更新了什麼、版本資訊。
//! 手冊跟套件授權清單放在程式資料夾的 `docs`，跟程式同一版。不連網。

use std::path::{Path, PathBuf};

use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::*;
use tm_core::action::Action;

use super::Main;
use super::settings::{card, heading};
use crate::theme::Palette;
use crate::ui::{icon, popup};

const MANUAL: &str = "使用說明.html";
const LICENSES: &str = "THIRD-PARTY-LICENSES.html";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const BUILT: &str = env!("TM_BUILD_DATE");

/// `file:///…`，中文與空白照網址的寫法。
fn file_url(path: &Path) -> String {
    let mut url = String::from("file:///");
    for byte in path.to_string_lossy().replace('\\', "/").bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~/:".contains(&byte) {
            url.push(byte as char);
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

/// 回報問題要貼出去的路徑不帶使用者名稱。
fn hide_user(path: &str) -> String {
    let mut parts: Vec<&str> = path.split('\\').collect();
    if let Some(at) = parts.iter().position(|p| p.eq_ignore_ascii_case("Users"))
        && let Some(name) = parts.get_mut(at + 1)
    {
        *name = "<使用者>";
    }
    parts.join("\\")
}

impl Main {
    pub(super) fn about_settings(&self, colors: Palette, cx: &mut Context<Self>) -> Vec<Div> {
        let button = |id: &'static str, label: &'static str| {
            popup::button(id, label, false, colors)
                .tab_index(0)
                .test_support()
        };
        let data = self
            .history_dir
            .as_deref()
            .and_then(Path::parent)
            .map_or_else(
                || "這次不存檔".to_owned(),
                |folder| folder.display().to_string(),
            );
        let about = format!(
            "版本 {VERSION}（{BUILT} 建置）\n安裝位置：{}\n設定與紀錄：{data}\n發行者：Edward　授權：MIT",
            self.program_dir.display()
        );
        vec![
            heading("說明與關於"),
            card(
                "使用說明",
                "按 F1 也可以打開。裝在這台電腦裡，沒有網路也能看。",
                button("manual", "開啟使用說明")
                    .on_click(cx.listener(|m, _, w, cx| m.open_manual(false, w, cx))),
                colors,
            ),
            card(
                "這一版更新了什麼",
                format!("版本 {VERSION}"),
                button("whats-new", "看更新內容")
                    .on_click(cx.listener(|m, _, w, cx| m.open_manual(true, w, cx))),
                colors,
            ),
            card(
                "關於工作管理員 TM",
                about,
                button("copy-version", "複製版本資訊").on_click(cx.listener(|m, _, _, cx| {
                    let text = m.version_text();
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    m.notice = Some("已複製版本資訊".into());
                    cx.notify();
                })),
                colors,
            )
            // 左上角放程式圖示（跟標題列同一個）。
            .relative()
            .pl(px(56.))
            .child(div().absolute().left(px(16.)).top(px(16.)).child(icon(
                IconName::Activity,
                28.,
                colors.accent,
            ))),
            card(
                "開放原始碼套件",
                "這個程式用到的套件與它們的授權。",
                button("licenses", "看套件授權").on_click(cx.listener(|m, _, w, cx| {
                    if let Some(file) = m.document(LICENSES, "套件授權清單", cx) {
                        m.open_file(&file, w, cx);
                    }
                })),
                colors,
            ),
        ]
    }

    fn version_text(&self) -> String {
        format!(
            "工作管理員 TM {VERSION}（{BUILT} 建置）\nWindows 組建 {}\n安裝位置 {}",
            tm_win::windows_build(),
            hide_user(&self.program_dir.display().to_string())
        )
    }

    /// 程式資料夾裡的說明檔；不在就告訴使用者。
    fn document(&mut self, name: &str, what: &str, cx: &mut Context<Self>) -> Option<PathBuf> {
        let file = self.program_dir.join("docs").join(name);
        if file.is_file() {
            return Some(file);
        }
        self.notice = Some(
            format!(
                "找不到{what}：{}。用安裝包裝好的版本，程式資料夾裡才有。",
                file.display()
            )
            .into(),
        );
        cx.notify();
        None
    }

    fn open_file(&mut self, file: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let action = Action::Run {
            command: format!("\"{}\"", file.display()),
            elevated: false,
        };
        self.perform(vec![action], window, cx);
    }

    /// `news`：直接到「這一版新增什麼」那一段。
    pub(super) fn open_manual(&mut self, news: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(manual) = self.document(MANUAL, "使用說明", cx) else {
            return;
        };
        if !news {
            self.open_file(&manual, window, cx);
            return;
        }
        // 用檔案關聯開啟會把 `#new` 弄丟：先開一個只負責跳過去的小網頁。
        let jump = std::env::temp_dir().join("tm-whats-new.html");
        let page = format!(
            "<!doctype html><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"0;url={}#new\">",
            file_url(&manual)
        );
        match std::fs::write(&jump, page) {
            Ok(()) => self.open_file(&jump, window, cx),
            // 寫不了暫存檔：至少打開手冊（更新內容在最前面）。
            Err(_) => self.open_file(&manual, window, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{file_url, hide_user};

    #[test]
    fn the_report_has_no_user_name_and_the_address_is_encoded() {
        assert_eq!(
            hide_user(r"C:\Users\someone\AppData\Local\TM"),
            r"C:\Users\<使用者>\AppData\Local\TM"
        );
        assert_eq!(hide_user(r"D:\Apps\TM"), r"D:\Apps\TM");
        assert_eq!(
            file_url(std::path::Path::new(r"C:\a b\說.html")),
            "file:///C:/a%20b/%E8%AA%AA.html"
        );
    }
}
