//! 安裝畫面與安裝語言：只用 Windows Installer 自己的資料表，沒有自訂動作。
//!
//! 語言的決定順序：命令列或按鈕給的 `TMLANG` ＞ 登錄裡之前選的（`AppSearch` 讀進
//! `TMLANGSAVED`）＞ Windows（`UserLanguageID`，任何中文算繁體中文）。結果只表現在
//! 中、英兩個元件哪一個被啟用（[`chinese`]）；登錄值 `Language` 由被啟用的那個寫。

use std::io;

use msi::{Category, Value};

use crate::{Identity, Msi, NULL, col, n, s, table};

const DIALOG_VISIBLE: i32 = 1;
const DIALOG_MODAL: i32 = 2;
const DIALOG_MINIMIZE: i32 = 4;
const DIALOG_ERROR: i32 = 65536;
/// 控制項的 Visible + Enabled。
const SHOWN: i32 = 3;
const FONT: &str = "TmFont";

pub(crate) const ERROR_DIALOG: &str = "ErrorDlg";
pub(crate) const DEFAULT_FONT: &str = FONT;

/// 目前使用者的地區語言是中文。MSI 的條件不能取位元，只能一個一個列：
/// 台灣、中國、香港、新加坡、澳門。
pub(crate) const CHINESE_WINDOWS: &str = "UserLanguageID=1028 OR UserLanguageID=2052 OR \
     UserLanguageID=3076 OR UserLanguageID=4100 OR UserLanguageID=5124";

/// 這次安裝用繁體中文。
pub(crate) fn chinese() -> String {
    format!(
        "TMLANG~=\"zh\" OR NOT TMLANG~=\"en\" AND (TMLANGSAVED=\"zh\" OR \
         NOT TMLANGSAVED=\"en\" AND ({CHINESE_WINDOWS}))"
    )
}

fn english() -> String {
    format!("NOT ({})", chinese())
}

/// 要問語言：全新安裝、命令列沒給、以前也沒選過。
pub(crate) const ASK: &str = "NOT Installed AND NOT TMLANG AND NOT TMLANGSAVED";

/// 按鈕上的動作：事件、參數。
type Events = &'static [(&'static str, &'static str)];

struct Control {
    name: &'static str,
    kind: &'static str,
    /// x、y、寬、高（安裝程式的對話框單位）。
    at: [i32; 4],
    attributes: i32,
    property: Option<&'static str>,
    text: Option<String>,
    next: Option<&'static str>,
    events: Events,
    conditions: Vec<(&'static str, String)>,
}

fn control(name: &'static str, kind: &'static str, at: [i32; 4]) -> Control {
    Control {
        name,
        kind,
        at,
        attributes: SHOWN,
        property: None,
        text: None,
        next: None,
        events: &[],
        conditions: Vec::new(),
    }
}

fn text(name: &'static str, at: [i32; 4], value: &str) -> Control {
    let mut c = control(name, "Text", at);
    c.text = Some(value.to_string());
    c
}

fn button(name: &'static str, at: [i32; 4], label: &str, events: Events) -> Control {
    let mut c = control(name, "PushButton", at);
    c.text = Some(label.to_string());
    c.events = events;
    c
}

impl Control {
    fn next(mut self, name: &'static str) -> Self {
        self.next = Some(name);
        self
    }

    /// 平常藏著，`when` 成立才出現。`default` 的按鈕同時設成預設鍵。
    fn only_when(mut self, when: &str, default: bool) -> Self {
        self.attributes = 0;
        self.conditions.push(("Show", when.to_string()));
        self.conditions.push(("Enable", when.to_string()));
        if default {
            self.conditions.push(("Default", when.to_string()));
        }
        self
    }
}

struct Dialog {
    name: &'static str,
    size: [i32; 2],
    attributes: i32,
    first: &'static str,
    default: Option<&'static str>,
    cancel: Option<&'static str>,
    controls: Vec<Control>,
}

fn language_dialog(name: &'static str, first: &'static str) -> Dialog {
    Dialog {
        name,
        size: [260, 90],
        attributes: DIALOG_VISIBLE | DIALOG_MODAL | DIALOG_MINIMIZE,
        first,
        default: Some(first),
        cancel: Some("Cancel"),
        controls: vec![
            text("Ask", [20, 14, 220, 24], "請選擇語言\r\nChoose a language"),
            button(
                "Chinese",
                [20, 52, 70, 18],
                "繁體中文",
                &[("[TMLANG]", "zh"), ("EndDialog", "Return")],
            )
            .next("English"),
            button(
                "English",
                [96, 52, 70, 18],
                "English",
                &[("[TMLANG]", "en"), ("EndDialog", "Return")],
            )
            .next("Cancel"),
            button(
                "Cancel",
                [172, 52, 70, 18],
                "取消 Cancel",
                &[("EndDialog", "Exit")],
            )
            .next("Chinese"),
        ],
    }
}

/// 結束畫面（完成、取消、失敗）：每種只能有一個對話框，中英兩組控制項擇一出現。
fn end_dialog(name: &'static str, zh_message: &str, en_message: &str) -> Dialog {
    let (zh, en) = (chinese(), english());
    let at = [172, 70, 70, 18];
    let close: Events = &[("EndDialog", "Return")];
    Dialog {
        name,
        size: [260, 100],
        attributes: DIALOG_VISIBLE | DIALOG_MODAL | DIALOG_MINIMIZE,
        first: "CloseZh",
        default: Some("CloseZh"),
        cancel: Some("CloseZh"),
        controls: vec![
            text("MessageZh", [20, 16, 220, 44], zh_message).only_when(&zh, false),
            text("MessageEn", [20, 16, 220, 44], en_message).only_when(&en, false),
            button("CloseZh", at, "完成", close)
                .only_when(&zh, true)
                .next("CloseEn"),
            button("CloseEn", at, "Finish", close)
                .only_when(&en, true)
                .next("CloseZh"),
        ],
    }
}

fn progress_dialog() -> Dialog {
    let (zh, en) = (chinese(), english());
    let installing = "NOT REMOVE~=\"ALL\"";
    let removing = "REMOVE~=\"ALL\"";
    let both = |a: &str, b: &str| format!("{b} AND ({a})");
    let line = |name, value, language: &str, what| {
        text(name, [20, 16, 220, 24], value).only_when(&both(language, what), false)
    };
    let at = [172, 70, 70, 18];
    let stop: Events = &[("EndDialog", "Exit")];
    let mut bar = control("Bar", "ProgressBar", [20, 46, 220, 10]);
    bar.attributes = 65536 | 1;
    Dialog {
        name: "ProgressDlg",
        size: [260, 100],
        attributes: DIALOG_VISIBLE | DIALOG_MINIMIZE,
        first: "CancelZh",
        default: Some("CancelZh"),
        cancel: Some("CancelZh"),
        controls: vec![
            line(
                "InstallZh",
                "正在安裝工作管理員 TM，請稍候…",
                &zh,
                installing,
            ),
            line("InstallEn", "Installing Task Manager TM…", &en, installing),
            line("RemoveZh", "正在移除工作管理員 TM，請稍候…", &zh, removing),
            line("RemoveEn", "Removing Task Manager TM…", &en, removing),
            bar,
            button("CancelZh", at, "取消", stop)
                .only_when(&zh, true)
                .next("CancelEn"),
            button("CancelEn", at, "Cancel", stop)
                .only_when(&en, true)
                .next("CancelZh"),
        ],
    }
}

/// 錯誤訊息框（沒有它，完整介面下的錯誤訊息不會顯示）。七顆按鈕的名稱固定，
/// Installer 只建立用得到的那幾顆並自己排位置；這個框只能有一個，按鈕寫兩種語言。
fn error_dialog() -> Dialog {
    const BUTTONS: [(&str, &str, Events); 7] = [
        ("A", "中止 Abort", &[("EndDialog", "ErrorAbort")]),
        ("C", "取消 Cancel", &[("EndDialog", "ErrorCancel")]),
        ("I", "忽略 Ignore", &[("EndDialog", "ErrorIgnore")]),
        ("N", "否 No", &[("EndDialog", "ErrorNo")]),
        ("O", "確定 OK", &[("EndDialog", "ErrorOk")]),
        ("R", "重試 Retry", &[("EndDialog", "ErrorRetry")]),
        ("Y", "是 Yes", &[("EndDialog", "ErrorYes")]),
    ];
    let mut controls = vec![text("ErrorText", [15, 12, 270, 60], "[ErrorText]")];
    controls.extend(
        BUTTONS
            .into_iter()
            .map(|(name, label, events)| button(name, [120, 80, 60, 18], label, events)),
    );
    Dialog {
        name: ERROR_DIALOG,
        size: [300, 108],
        attributes: DIALOG_VISIBLE | DIALOG_MODAL | DIALOG_MINIMIZE | DIALOG_ERROR,
        first: "ErrorText",
        default: None,
        cancel: None,
        controls,
    }
}

/// 故意沒有 `FilesInUse`（與 `MsiRMFilesInUse`）對話框，也沒有 `ListBox` 表：
/// 程式開著時執行檔會先移走再複製，不需要問人。
/// ICE20 因此會報缺 `FilesInUse`，`tools\check-ice.ps1` 只放行那一條。
fn dialogs() -> Vec<Dialog> {
    vec![
        language_dialog("LanguageZhDlg", "Chinese"),
        language_dialog("LanguageEnDlg", "English"),
        progress_dialog(),
        error_dialog(),
        end_dialog(
            "ExitDlg",
            "工作管理員 TM 已經裝好了。\r\n可以從開始功能表或桌面打開。",
            "Task Manager TM is installed.\r\nOpen it from the Start menu or the desktop.",
        ),
        end_dialog(
            "UserExitDlg",
            "已經取消，電腦上的東西沒有變。",
            "Canceled. Nothing on your computer was changed.",
        ),
        end_dialog(
            "FatalErrorDlg",
            "沒有完成，電腦上的東西維持原樣。\r\n可以再試一次。",
            "Setup didn't finish. Your computer is as it was before.\r\nYou can try again.",
        ),
    ]
}

/// 畫面與語言用到的資料表。
pub(crate) fn write_tables(package: &mut Msi, identity: &Identity) -> io::Result<()> {
    let mut dialog_rows = Vec::new();
    let mut control_rows = Vec::new();
    let mut event_rows = Vec::new();
    let mut condition_rows = Vec::new();
    for dialog in dialogs() {
        let option = |value: Option<&str>| value.map_or(NULL, s);
        dialog_rows.push(vec![
            s(dialog.name),
            n(50),
            n(50),
            n(dialog.size[0]),
            n(dialog.size[1]),
            n(dialog.attributes),
            s("TM"),
            s(dialog.first),
            option(dialog.default),
            option(dialog.cancel),
        ]);
        for c in dialog.controls {
            control_rows.push(vec![
                s(dialog.name),
                s(c.name),
                s(c.kind),
                n(c.at[0]),
                n(c.at[1]),
                n(c.at[2]),
                n(c.at[3]),
                n(c.attributes),
                option(c.property),
                c.text.map_or(NULL, s),
                option(c.next),
                NULL,
            ]);
            for (order, (event, argument)) in (1..).zip(c.events) {
                event_rows.push(vec![
                    s(dialog.name),
                    s(c.name),
                    s(*event),
                    s(*argument),
                    s("1"),
                    n(order),
                ]);
            }
            for (action, condition) in c.conditions {
                condition_rows.push(vec![s(dialog.name), s(c.name), s(action), s(condition)]);
            }
        }
    }

    let name = |column: &str| col(column).primary_key().id_string(72);
    let control_name = |column: &str| col(column).primary_key().id_string(50);
    let coordinate = |column: &str| col(column).range(0, 32767).int16();
    let optional_control = |column: &str| col(column).nullable().id_string(50);
    let text_column = |column: &str| col(column).nullable().localizable().text_string(0);
    table(
        package,
        "Dialog",
        vec![
            name("Dialog"),
            col("HCentering").range(0, 100).int16(),
            col("VCentering").range(0, 100).int16(),
            coordinate("Width"),
            coordinate("Height"),
            col("Attributes").nullable().int32(),
            text_column("Title"),
            col("Control_First").id_string(50),
            optional_control("Control_Default"),
            optional_control("Control_Cancel"),
        ],
        dialog_rows,
    )?;
    table(
        package,
        "Control",
        vec![
            col("Dialog_")
                .primary_key()
                .foreign_key("Dialog", 1)
                .id_string(72),
            control_name("Control"),
            col("Type").id_string(20),
            coordinate("X"),
            coordinate("Y"),
            coordinate("Width"),
            coordinate("Height"),
            col("Attributes").nullable().int32(),
            col("Property").nullable().id_string(72),
            text_column("Text"),
            optional_control("Control_Next"),
            text_column("Help"),
        ],
        control_rows,
    )?;
    table(
        package,
        "ControlEvent",
        vec![
            col("Dialog_")
                .primary_key()
                .foreign_key("Dialog", 1)
                .id_string(72),
            control_name("Control_"),
            col("Event")
                .primary_key()
                .category(Category::Formatted)
                .string(50),
            col("Argument")
                .primary_key()
                .category(Category::Formatted)
                .string(255),
            col("Condition")
                .primary_key()
                .nullable()
                .category(Category::Condition)
                .string(255),
            col("Ordering").nullable().range(0, 32767).int16(),
        ],
        event_rows,
    )?;
    table(
        package,
        "ControlCondition",
        vec![
            col("Dialog_")
                .primary_key()
                .foreign_key("Dialog", 1)
                .id_string(72),
            control_name("Control_"),
            col("Action")
                .primary_key()
                .enum_values(&["Default", "Disable", "Enable", "Hide", "Show"])
                .string(50),
            col("Condition")
                .primary_key()
                .category(Category::Condition)
                .string(255),
        ],
        condition_rows,
    )?;
    table(
        package,
        "EventMapping",
        vec![
            col("Dialog_")
                .primary_key()
                .foreign_key("Dialog", 1)
                .id_string(72),
            control_name("Control_"),
            col("Event").primary_key().id_string(50),
            col("Attribute").id_string(50),
        ],
        vec![vec![
            s("ProgressDlg"),
            s("Bar"),
            s("SetProgress"),
            s("Progress"),
        ]],
    )?;
    table(
        package,
        "TextStyle",
        vec![
            name("TextStyle"),
            col("FaceName").text_string(32),
            col("Size").range(0, 32767).int16(),
            col("Color").nullable().range(0, 16_777_215).int32(),
            col("StyleBits").nullable().range(0, 15).int16(),
        ],
        vec![vec![s(FONT), s("Microsoft JhengHei UI"), n(9), NULL, NULL]],
    )?;
    table(
        package,
        "AppSearch",
        vec![name("Property"), name("Signature_")],
        vec![vec![s("TMLANGSAVED"), s("saved_language")]],
    )?;
    table(
        package,
        "RegLocator",
        vec![
            name("Signature_"),
            col("Root").range(0, 3).int16(),
            col("Key").category(Category::RegPath).string(255),
            col("Name").nullable().formatted_string(255),
            col("Type").nullable().range(0, 18).int16(),
        ],
        // 1 = HKCU；2 = 原樣讀登錄值。
        vec![vec![
            s("saved_language"),
            n(1),
            s(identity.registry_key),
            s("Language"),
            n(2),
        ]],
    )?;
    // AppSearch 要有這張表；找登錄值不需要任何一列。
    table(
        package,
        "Signature",
        vec![
            name("Signature"),
            col("FileName").text_string(255),
            col("MinVersion").nullable().text_string(20),
            col("MaxVersion").nullable().text_string(20),
            col("MinSize").nullable().range(0, i32::MAX).int32(),
            col("MaxSize").nullable().range(0, i32::MAX).int32(),
            col("MinDate").nullable().range(0, i32::MAX).int32(),
            col("MaxDate").nullable().range(0, i32::MAX).int32(),
            col("Languages").nullable().text_string(255),
        ],
        Vec::<Vec<Value>>::new(),
    )?;
    Ok(())
}
