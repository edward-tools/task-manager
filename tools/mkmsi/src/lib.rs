//! 產生工作管理員 TM 的 MSI。
//!
//! 同樣的輸入會產生一模一樣的位元組：GUID 由固定命名空間加名稱算出來，
//! 所有時間都是固定值。

use std::fmt;
use std::io::{self, Cursor, Read, Write};
use std::str::FromStr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use msi::{Category, CodePage, Column, ColumnBuilder, Insert, Package, PackageType, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

mod ui;

/// 所有 GUID 的命名空間。**不可以改**：改了升級與移除就認不得舊版。
const NAMESPACE: Uuid = Uuid::from_u128(0x9ee1_e9ed_9b19_41fd_a239_282a_ef41_0a5b);

pub const PRODUCT_NAME: &str = "工作管理員 TM";

/// 安裝包在電腦上認得出自己的那幾樣。正式打包只用 [`RELEASE`]；
/// 測試安裝用另一組，才不會碰到使用者裝著的正式版。
pub struct Identity {
    pub namespace: Uuid,
    pub product_name: &'static str,
    /// `短名|長名`。
    pub folder: &'static str,
    /// `短名|長名`。
    pub shortcut: &'static str,
    /// 英文安裝的捷徑名稱，`短名|長名`。一定要跟 `shortcut` 不同名。
    pub shortcut_en: &'static str,
    pub registry_key: &'static str,
}

pub const RELEASE: Identity = Identity {
    namespace: NAMESPACE,
    product_name: PRODUCT_NAME,
    folder: FOLDER,
    shortcut: SHORTCUT_NAME,
    shortcut_en: SHORTCUT_NAME_EN,
    registry_key: "Software\\TaskManagerTm",
};
const MANUFACTURER: &str = "Edward";
const LANGUAGE: &str = "1028";
const FOLDER: &str = "TASKMA~1|TaskManagerTm";
const SHORTCUT_NAME: &str = "TMTM|工作管理員 TM";
const SHORTCUT_NAME_EN: &str = "TMEN|Task Manager TM";
const ICON_NAME: &str = "tm.ico";
/// `RemoveFiles` 的條件：有人會把檔案複製回來才移走。三種情況：移除；沒有指定
/// REINSTALLMODE（全新安裝與一般升級）；模式含會複製執行檔的字母 p o e d a（開著的
/// 程式占住檔案，要先移走）。c 只比對檢查碼，我們的檔案沒有檢查碼屬性，移走就回不來；
/// m u s v 不複製檔案。
const REMOVE_FILES_WHEN: &str = r#"REMOVE~="ALL" OR NOT REINSTALLMODE OR REINSTALLMODE~><"p" OR REINSTALLMODE~><"o" OR REINSTALLMODE~><"e" OR REINSTALLMODE~><"d" OR REINSTALLMODE~><"a""#;
const CAB_NAME: &str = "product.cab";
const NEWER_MESSAGE: &str = "已經安裝了比較新的版本的工作管理員 TM，不能用舊版蓋過去。\
     如果一定要換回舊版，請先移除目前的版本，再安裝舊版。";
const NEWER_MESSAGE_EN: &str = "A newer version of Task Manager TM is already installed, \
     so this older one can't be installed over it. To go back, remove the current version \
     first, then install the older one.";
/// 摘要資訊、資料庫時間戳記與 CAB 裡的檔案時間：固定 2026-01-01 00:00 UTC。
const FIXED_UNIX_SECONDS: u64 = 1_767_225_600;

const SUMMARY_STREAM: &str = "\u{5}SummaryInformation";

/// 安裝包裡的執行檔。
pub const EXECUTABLES: [&str; 4] = ["tm.exe", "tm-admin.exe", "tm-dump.exe", "tm-ai.exe"];

/// 給 AI 工具看的說明，裝在 `agent\` 子資料夾。
pub const DOCUMENTS: [&str; 3] = ["SKILL.md", "AGENT-GUIDE.md", "安裝到AI工具.md"];

/// `agent\` 裡有才裝的說明（英文版），排在 [`DOCUMENTS`] 後面。`en/` 開頭的裝到 `agent\en\`。
pub const OPTIONAL_DOCUMENTS: [&str; 3] = [
    "install-for-ai-tools.md",
    "en/SKILL.md",
    "en/AGENT-GUIDE.md",
];

/// 這個 `agent` 資料夾要打包的說明檔。
pub fn document_names(agent_dir: &std::path::Path) -> Vec<&'static str> {
    let present = OPTIONAL_DOCUMENTS
        .into_iter()
        .filter(|name| agent_dir.join(name).is_file());
    DOCUMENTS.into_iter().chain(present).collect()
}

/// 給使用者看的說明，裝在 `docs\` 子資料夾；程式的「說明與關於」照這兩個名稱找。
pub const MANUALS: [&str; 2] = ["使用說明.html", "THIRD-PARTY-LICENSES.html"];

/// 有才裝的英文手冊，排在 [`MANUALS`] 後面。
pub const OPTIONAL_MANUALS: [&str; 1] = ["user-guide.html"];

pub fn file_name(version: Version) -> String {
    format!("工作管理員TM-{version}-x64.msi")
}

// 下面幾個名稱裡的 `user` 不可以改：改了升級與移除就認不得舊版。
impl Identity {
    fn guid(&self, name: &str) -> String {
        braced(Uuid::new_v5(&self.namespace, name.as_bytes()))
    }

    pub fn upgrade_code(&self) -> String {
        self.guid("upgrade:user")
    }

    pub fn product_code(&self, version: Version) -> String {
        self.guid(&format!("product:user:{version}"))
    }

    /// 元件 GUID 跨版本不變。
    pub fn component_id(&self) -> String {
        self.guid("component:user:main")
    }

    /// 中、英捷徑各一個元件（同時寫登錄值 `Language`），安裝時擇一。
    pub fn language_component_id(&self, language: &str) -> String {
        self.guid(&format!("component:user:lang-{language}"))
    }

    /// `agent\` 資料夾的元件。
    pub fn agent_component_id(&self) -> String {
        self.guid("component:user:agent")
    }

    /// `agent\en\` 資料夾的元件。
    pub fn agent_en_component_id(&self) -> String {
        self.guid("component:user:agent-en")
    }

    /// `docs\` 資料夾的元件。
    pub fn docs_component_id(&self) -> String {
        self.guid("component:user:docs")
    }
}

pub fn upgrade_code() -> String {
    RELEASE.upgrade_code()
}

pub fn product_code(version: Version) -> String {
    RELEASE.product_code(version)
}

pub fn component_id() -> String {
    RELEASE.component_id()
}

pub fn agent_component_id() -> String {
    RELEASE.agent_component_id()
}

pub fn docs_component_id() -> String {
    RELEASE.docs_component_id()
}

/// MSI 只比前三段：主、次（各 0–255）、組建（0–65535）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version(pub u8, pub u8, pub u16);

impl FromStr for Version {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let bad = || format!("版本要是 x.y.z（x、y 到 255，z 到 65535）：{text}");
        let parts: Vec<&str> = text.split('.').collect();
        let [a, b, c] = parts.as_slice() else {
            return Err(bad());
        };
        Ok(Version(
            a.parse().map_err(|_| bad())?,
            b.parse().map_err(|_| bad())?,
            c.parse().map_err(|_| bad())?,
        ))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

pub struct Source {
    pub name: String,
    pub data: Vec<u8>,
}

pub struct Input<'a> {
    pub version: Version,
    /// 順序與名稱要等於 [`EXECUTABLES`]。
    pub files: &'a [Source],
    /// 順序與名稱要等於 [`DOCUMENTS`]，後面可以照順序接 [`OPTIONAL_DOCUMENTS`] 裡的幾個。
    pub documents: &'a [Source],
    /// 順序與名稱要等於 [`MANUALS`]。
    pub manuals: &'a [Source],
    pub icon: &'a [u8],
}

fn braced(id: Uuid) -> String {
    format!("{{{}}}", id.hyphenated()).to_ascii_uppercase()
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect()
}

/// MSI 的檔案鍵（也是 CAB 裡的檔名）只能是 ASCII 英數、`_`、`.`。
fn file_key(name: &str) -> String {
    match name {
        "安裝到AI工具.md" => "agent_install.md".to_string(),
        "使用說明.html" => "manual.html".to_string(),
        other => other.replace(['-', '/'], "_"),
    }
}

/// `短檔名|長檔名`。
fn file_name_column(name: &str) -> String {
    // 子資料夾由元件決定，這一欄只有檔名。
    match name.strip_prefix("en/").unwrap_or(name) {
        "tm.exe" => name.to_string(),
        "tm-admin.exe" => "TM-ADMIN.EXE|tm-admin.exe".to_string(),
        "tm-dump.exe" => "TM-DUMP.EXE|tm-dump.exe".to_string(),
        "tm-ai.exe" => "TM-AI.EXE|tm-ai.exe".to_string(),
        "AGENT-GUIDE.md" => "AGENTG~1.MD|AGENT-GUIDE.md".to_string(),
        // 短檔名只用 ASCII。
        "安裝到AI工具.md" => "AITOOLS.MD|安裝到AI工具.md".to_string(),
        "install-for-ai-tools.md" => "AIINST~1.MD|install-for-ai-tools.md".to_string(),
        "使用說明.html" => "MANUAL.HTM|使用說明.html".to_string(),
        "user-guide.html" => "USERGU~1.HTM|user-guide.html".to_string(),
        "THIRD-PARTY-LICENSES.html" => "LICENSES.HTM|THIRD-PARTY-LICENSES.html".to_string(),
        other => other.to_string(),
    }
}

fn fixed_time() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(FIXED_UNIX_SECONDS)
}

/// 產生一個 MSI 的完整內容。
pub fn build(input: &Input) -> io::Result<Vec<u8>> {
    build_as(input, &RELEASE)
}

/// 同 [`build`]，身分由呼叫端給（安裝測試用）。
pub fn build_as(input: &Input, identity: &Identity) -> io::Result<Vec<u8>> {
    let names: Vec<&str> = input.files.iter().map(|f| f.name.as_str()).collect();
    if names != EXECUTABLES {
        return Err(io::Error::other(format!(
            "要的檔案是 {EXECUTABLES:?}，給的是 {names:?}"
        )));
    }
    let names: Vec<&str> = input.documents.iter().map(|f| f.name.as_str()).collect();
    let (required, optional) = names.split_at(names.len().min(DOCUMENTS.len()));
    let mut allowed = OPTIONAL_DOCUMENTS.iter();
    if required != DOCUMENTS || !optional.iter().all(|name| allowed.any(|a| a == name)) {
        return Err(io::Error::other(format!(
            "要的說明檔是 {DOCUMENTS:?}，給的是 {names:?}"
        )));
    }
    let names: Vec<&str> = input.manuals.iter().map(|f| f.name.as_str()).collect();
    let (required, optional) = names.split_at(names.len().min(MANUALS.len()));
    if required != MANUALS || !(optional.is_empty() || optional == OPTIONAL_MANUALS) {
        return Err(io::Error::other(format!(
            "要的使用者說明是 {MANUALS:?}，給的是 {names:?}"
        )));
    }
    // PackageCode 要跟著內容走：先用全零做一次，拿那份的雜湊算出代碼再做一次。
    let draft = assemble(input, identity, &braced(Uuid::nil()))?;
    let code = identity.guid(&format!("package:{}", sha256_hex(&draft)));
    assemble(input, identity, &code)
}

fn assemble(input: &Input, identity: &Identity, package_code: &str) -> io::Result<Vec<u8>> {
    let mut package = Package::create(PackageType::Installer, Cursor::new(Vec::new()))?;
    package.set_database_codepage(CodePage::Windows950);

    write_tables(&mut package, input, identity)?;

    package
        .write_stream(&format!("Icon.{ICON_NAME}"))?
        .write_all(input.icon)?;
    let cab = cabinet(
        input
            .files
            .iter()
            .chain(input.documents)
            .chain(input.manuals),
    )?;
    package.write_stream(CAB_NAME)?.write_all(&cab)?;

    let bytes = package.into_inner()?.into_inner();
    finish(bytes, identity, package_code)
}

/// 摘要資訊自己寫（`msi` 套件在非 UTF-8 字碼頁下會把位移算錯），
/// 並把複合檔的時間戳記固定住。
fn finish(bytes: Vec<u8>, identity: &Identity, package_code: &str) -> io::Result<Vec<u8>> {
    let mut file = cfb::CompoundFile::open(Cursor::new(bytes))?;
    mark_double_byte_strings(&mut file)?;
    file.create_stream(SUMMARY_STREAM)?
        .write_all(&summary_information(identity, package_code))?;
    file.set_created_time("/", fixed_time())?;
    file.set_modified_time("/", fixed_time())?;
    file.flush()?;
    Ok(file.into_inner().into_inner())
}

/// 資料表串流在複合檔裡的名稱（MSI 的壓縮編碼，`msi` 套件沒有公開）。
pub fn table_stream_name(table: &str) -> String {
    const ALPHABET: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz._";
    let value = |c: char| ALPHABET.find(c).expect("資料表名稱只用英數、.、_") as u32;
    let chars: Vec<char> = table.chars().collect();
    let mut name = String::from('\u{4840}');
    for pair in chars.chunks(2) {
        let code = match pair {
            [a, b] => 0x3800 + value(*a) + (value(*b) << 6),
            _ => 0x4800 + value(pair[0]),
        };
        name.push(char::from_u32(code).expect("在基本多文種平面內"));
    }
    name
}

/// Windows Installer 在字串池用參考次數的最高位標記「含雙位元組字元」，`msi` 套件沒設。
/// 沒設的話 ICE30 對中文檔名會內部錯誤，msi.dll 改寫資料庫時中文字串也會壞掉。
fn mark_double_byte_strings(file: &mut cfb::CompoundFile<Cursor<Vec<u8>>>) -> io::Result<()> {
    let mut read = |table: &str| -> io::Result<Vec<u8>> {
        let mut data = Vec::new();
        file.open_stream(table_stream_name(table))?
            .read_to_end(&mut data)?;
        Ok(data)
    };
    let mut pool = read("_StringPool")?;
    let data = read("_StringData")?;
    let mut offset = 0;
    // 前 4 個位元組是字碼頁，之後每個字串是長度、參考次數各 2 個位元組。
    for entry in pool[4..].as_chunks_mut::<4>().0 {
        let length = usize::from(u16::from_le_bytes([entry[0], entry[1]]));
        let references = u16::from_le_bytes([entry[2], entry[3]]);
        if length == 0 && references != 0 {
            return Err(io::Error::other("不支援超過 64 KB 的字串"));
        }
        let text = data
            .get(offset..offset + length)
            .ok_or_else(|| io::Error::other("字串池對不上"))?;
        if !text.is_ascii() {
            entry[2..].copy_from_slice(&(references | 0x8000).to_le_bytes());
        }
        offset += length;
    }
    file.create_stream(table_stream_name("_StringPool"))?
        .write_all(&pool)
}

enum Property {
    Short(i16),
    Long(i32),
    Text(&'static str),
    Owned(String),
    Time,
}

/// OLE 屬性集（[MS-OLEPS]），字串用字碼頁 950。
fn summary_information(identity: &Identity, package_code: &str) -> Vec<u8> {
    let properties = [
        (1, Property::Short(950)),
        (2, Property::Text("Installation Database")),
        (3, Property::Text(identity.product_name)),
        (4, Property::Text(MANUFACTURER)),
        (5, Property::Text("Installer")),
        (6, Property::Text(identity.product_name)),
        (7, Property::Owned(format!("x64;{LANGUAGE}"))),
        (9, Property::Owned(package_code.to_string())),
        (12, Property::Time),
        (13, Property::Time),
        // 需要的 Windows Installer 版本 5.0。
        (14, Property::Long(500)),
        // 2 = 壓縮的來源檔，8 = 不需要提高權限。
        (15, Property::Long(10)),
        (18, Property::Text("mkmsi")),
        (19, Property::Long(2)),
    ];
    let mut values = Vec::new();
    let mut index = Vec::new();
    let header = 8 + 8 * properties.len();
    for (id, property) in &properties {
        index.extend_from_slice(&u32::to_le_bytes(*id));
        index.extend_from_slice(&((header + values.len()) as u32).to_le_bytes());
        let mut text = |value: &str| {
            let mut bytes = CodePage::Windows950.encode(value);
            bytes.push(0);
            values.extend_from_slice(&30u32.to_le_bytes());
            values.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            bytes.resize(bytes.len().next_multiple_of(4), 0);
            values.extend_from_slice(&bytes);
        };
        match property {
            Property::Text(value) => text(value),
            Property::Owned(value) => text(value),
            Property::Short(value) => {
                values.extend_from_slice(&2u32.to_le_bytes());
                values.extend_from_slice(&i32::from(*value).to_le_bytes());
            }
            Property::Long(value) => {
                values.extend_from_slice(&3u32.to_le_bytes());
                values.extend_from_slice(&value.to_le_bytes());
            }
            Property::Time => {
                // FILETIME：1601 年起的 100 奈秒數。
                let ticks = (FIXED_UNIX_SECONDS + 11_644_473_600) * 10_000_000;
                values.extend_from_slice(&64u32.to_le_bytes());
                values.extend_from_slice(&ticks.to_le_bytes());
            }
        }
    }
    let mut out = vec![0xfe, 0xff, 0, 0, 10, 0, 2, 0];
    out.extend_from_slice(&[0; 16]);
    out.extend_from_slice(&1u32.to_le_bytes());
    // FMTID_SummaryInformation
    out.extend_from_slice(b"\xe0\x85\x9f\xf2\xf9\x4f\x68\x10\xab\x91\x08\x00\x2b\x27\xb3\xd9");
    out.extend_from_slice(&48u32.to_le_bytes());
    out.extend_from_slice(&((header + values.len()) as u32).to_le_bytes());
    out.extend_from_slice(&(properties.len() as u32).to_le_bytes());
    out.extend_from_slice(&index);
    out.extend_from_slice(&values);
    out
}

/// 一個 MSZIP 資料夾，成員名稱等於 File 表的鍵，順序等於 Sequence。
fn cabinet<'a>(files: impl Iterator<Item = &'a Source> + Clone) -> io::Result<Vec<u8>> {
    let time = time::PrimitiveDateTime::new(
        time::Date::from_calendar_date(2026, time::Month::January, 1).map_err(io::Error::other)?,
        time::Time::MIDNIGHT,
    );
    let mut builder = cab::CabinetBuilder::new();
    let folder = builder.add_folder(cab::CompressionType::MsZip);
    for file in files.clone() {
        folder.add_file(file_key(&file.name)).set_datetime(time);
    }
    let mut writer = builder.build(Cursor::new(Vec::new()))?;
    let mut sources = files;
    while let Some(mut member) = writer.next_file()? {
        let source = sources
            .next()
            .ok_or_else(|| io::Error::other("CAB 成員太多"))?;
        io::copy(&mut source.data.as_slice(), &mut member)?;
    }
    Ok(writer.finish()?.into_inner())
}

type Msi = Package<Cursor<Vec<u8>>>;

/// `_Validation` 的類別：Windows 的 ICE03 不認 `msi` 套件寫出的 `GUID`，
/// 所以 GUID 欄用 `UpperCase`（本來就一律大寫）。只有驗證工具會讀這張表。
const GUID_CATEGORY: Category = Category::UpperCase;

fn table(
    package: &mut Msi,
    name: &str,
    columns: Vec<Column>,
    rows: Vec<Vec<Value>>,
) -> io::Result<()> {
    package.create_table(name, columns)?;
    if !rows.is_empty() {
        package.insert_rows(Insert::into(name).rows(rows))?;
    }
    Ok(())
}

fn col(name: &str) -> ColumnBuilder {
    Column::build(name)
}

fn id(name: &str) -> Column {
    col(name).id_string(72)
}

fn key(name: &str) -> Column {
    col(name).primary_key().id_string(72)
}

fn s(value: impl Into<String>) -> Value {
    Value::Str(value.into())
}

fn n(value: i32) -> Value {
    Value::Int(value)
}

const NULL: Value = Value::Null;

fn write_tables(package: &mut Msi, input: &Input, identity: &Identity) -> io::Result<()> {
    let version = input.version;

    let properties = vec![
        ("ProductCode", identity.product_code(version)),
        ("ProductName", identity.product_name.to_string()),
        ("ProductVersion", version.to_string()),
        ("ProductLanguage", LANGUAGE.to_string()),
        ("Manufacturer", MANUFACTURER.to_string()),
        ("UpgradeCode", identity.upgrade_code()),
        ("ARPPRODUCTICON", ICON_NAME.to_string()),
        ("ARPNOMODIFY", "1".to_string()),
        (
            "SecureCustomProperties",
            "NEWERVERSIONDETECTED;OLDERVERSIONFOUND;TMLANG;TMLANGSAVED".to_string(),
        ),
        ("ErrorDialog", ui::ERROR_DIALOG.to_string()),
        ("DefaultUIFont", ui::DEFAULT_FONT.to_string()),
        // 不關使用者開著的程式（可能正在記錄或建立傾印檔），也不自動重開機。
        ("MSIRESTARTMANAGERCONTROL", "DisableShutdown".to_string()),
        ("REBOOT", "ReallySuppress".to_string()),
    ];
    table(
        package,
        "Property",
        vec![key("Property"), col("Value").localizable().text_string(0)],
        properties
            .into_iter()
            .map(|(k, v)| vec![s(k), s(v)])
            .collect(),
    )?;

    // 有英文版說明才有 `agent\en\`。
    let english = input.documents.iter().any(|f| f.name.starts_with("en/"));
    let mut directories = vec![
        ("TARGETDIR", None, "SourceDir"),
        ("DesktopFolder", Some("TARGETDIR"), "."),
        ("LocalAppDataFolder", Some("TARGETDIR"), "."),
        ("ProgramsDir", Some("LocalAppDataFolder"), "Programs"),
        ("INSTALLFOLDER", Some("ProgramsDir"), identity.folder),
        ("AGENTFOLDER", Some("INSTALLFOLDER"), "agent"),
        ("DOCSFOLDER", Some("INSTALLFOLDER"), "docs"),
        ("ProgramMenuFolder", Some("TARGETDIR"), "."),
    ];
    if english {
        directories.push(("AGENTENFOLDER", Some("AGENTFOLDER"), "en"));
    }
    table(
        package,
        "Directory",
        vec![
            key("Directory"),
            col("Directory_Parent")
                .nullable()
                .foreign_key("Directory", 1)
                .id_string(72),
            col("DefaultDir")
                .localizable()
                .category(Category::DefaultDir)
                .string(255),
        ],
        directories
            .into_iter()
            .map(|(dir, parent, default)| vec![s(dir), parent.map_or(NULL, s), s(default)])
            .collect(),
    )?;

    // 一個資料夾一個元件，KeyPath 是 HKCU 識別值。捷徑另外分中、英兩個元件。
    let mut components = vec![
        vec![
            s("main"),
            s(identity.component_id()),
            s("INSTALLFOLDER"),
            n(260),
            NULL,
            s("installed"),
        ],
        vec![
            s("agent"),
            s(identity.agent_component_id()),
            s("AGENTFOLDER"),
            n(260),
            NULL,
            s("agent_installed"),
        ],
        vec![
            s("docs"),
            s(identity.docs_component_id()),
            s("DOCSFOLDER"),
            n(260),
            NULL,
            s("docs_installed"),
        ],
    ];
    if english {
        components.push(vec![
            s("agent_en"),
            s(identity.agent_en_component_id()),
            s("AGENTENFOLDER"),
            n(260),
            NULL,
            s("agent_en_installed"),
        ]);
    }
    // 260 之外的 64（transitive）：重裝、修復時重新判斷條件，換語言才換得掉。
    let chinese = ui::chinese();
    for (language, condition) in [("zh", chinese.clone()), ("en", format!("NOT ({chinese})"))] {
        components.push(vec![
            s(format!("lang_{language}")),
            s(identity.language_component_id(language)),
            s("INSTALLFOLDER"),
            n(324),
            s(condition),
            s(format!("language_{language}")),
        ]);
    }
    let feature_components = ["main", "agent", "docs", "lang_zh", "lang_en"]
        .into_iter()
        .chain(english.then_some("agent_en"))
        .map(|component| vec![s("Main"), s(component)])
        .collect();
    table(
        package,
        "Component",
        vec![
            key("Component"),
            col("ComponentId")
                .nullable()
                .category(GUID_CATEGORY)
                .string(38),
            col("Directory_").foreign_key("Directory", 1).id_string(72),
            col("Attributes").int16(),
            col("Condition")
                .nullable()
                .category(Category::Condition)
                .string(255),
            col("KeyPath").nullable().id_string(72),
        ],
        components,
    )?;

    table(
        package,
        "Feature",
        vec![
            col("Feature").primary_key().id_string(38),
            col("Feature_Parent")
                .nullable()
                .foreign_key("Feature", 1)
                .id_string(38),
            col("Title").nullable().localizable().text_string(64),
            col("Description").nullable().localizable().text_string(255),
            col("Display").nullable().range(0, 32767).int16(),
            col("Level").range(0, 32767).int16(),
            col("Directory_")
                .nullable()
                .foreign_key("Directory", 1)
                .category(Category::UpperCase)
                .string(72),
            col("Attributes")
                .enum_values(&[
                    "0", "1", "2", "4", "5", "6", "8", "9", "10", "16", "17", "18", "20", "21",
                    "22", "24", "25", "26", "32", "33", "34", "36", "37", "38", "48", "49", "50",
                    "52", "53", "54",
                ])
                .int16(),
        ],
        vec![vec![
            s("Main"),
            NULL,
            s(identity.product_name),
            NULL,
            n(1),
            n(1),
            s("INSTALLFOLDER"),
            n(0),
        ]],
    )?;
    table(
        package,
        "FeatureComponents",
        vec![
            col("Feature_")
                .primary_key()
                .foreign_key("Feature", 1)
                .id_string(38),
            col("Component_")
                .primary_key()
                .foreign_key("Component", 1)
                .id_string(72),
        ],
        feature_components,
    )?;

    // 版本欄跟 MSI 版本走：正式版兩者本來就相同；測試用的 1.0.1 只改這裡，
    // 版本一樣的話 Windows Installer 會判定「不用複製」，移掉舊版後檔案就不見了。
    let file_version = format!("{version}.0");
    let mut files = Vec::new();
    for (sequence, file) in (1..).zip(input.files) {
        let size = i32::try_from(file.data.len()).map_err(io::Error::other)?;
        files.push(vec![
            s(file_key(&file.name)),
            s("main"),
            s(file_name_column(&file.name)),
            n(size),
            s(file_version.clone()),
            s(LANGUAGE),
            // 512 = 必要檔案。
            n(512),
            n(sequence),
        ]);
    }
    // 說明檔沒有版本號。用「伴隨檔」（版本欄填 `tm.exe` 的檔案鍵）讓它們跟著 `tm.exe`
    // 一起換新；否則照無版本檔的規則，改過的檔會先判定不複製、再隨舊版移除而不見。
    let documents = input.documents.iter().map(|file| {
        let english = file.name.starts_with("en/");
        (if english { "agent_en" } else { "agent" }, file)
    });
    let manuals = input.manuals.iter().map(|file| ("docs", file));
    for (sequence, (component, file)) in (files.len() as i32 + 1..).zip(documents.chain(manuals)) {
        let size = i32::try_from(file.data.len()).map_err(io::Error::other)?;
        files.push(vec![
            s(file_key(&file.name)),
            s(component),
            s(file_name_column(&file.name)),
            n(size),
            s(file_key("tm.exe")),
            NULL,
            n(512),
            n(sequence),
        ]);
    }
    let last_sequence = files.len() as i32;
    table(
        package,
        "File",
        vec![
            key("File"),
            col("Component_").foreign_key("Component", 1).id_string(72),
            col("FileName")
                .localizable()
                .category(Category::Filename)
                .string(255),
            col("FileSize").range(0, i32::MAX).int32(),
            // 伴隨檔的版本欄放的是檔案鍵，`Version` 類別會擋掉。
            col("Version")
                .nullable()
                .category(Category::Text)
                .string(72),
            col("Language")
                .nullable()
                .category(Category::Language)
                .string(20),
            col("Attributes").nullable().range(0, 32767).int16(),
            col("Sequence").range(1, i32::MAX).int32(),
        ],
        files,
    )?;
    table(
        package,
        "Media",
        vec![
            col("DiskId").primary_key().range(1, 32767).int16(),
            col("LastSequence").range(0, i32::MAX).int32(),
            col("DiskPrompt").nullable().localizable().text_string(64),
            col("Cabinet")
                .nullable()
                .category(Category::Cabinet)
                .string(255),
            col("VolumeLabel").nullable().text_string(32),
            col("Source")
                .nullable()
                .category(Category::Property)
                .string(72),
        ],
        vec![vec![
            n(1),
            n(last_sequence),
            NULL,
            s(format!("#{CAB_NAME}")),
            NULL,
            NULL,
        ]],
    )?;

    table(
        package,
        "Registry",
        vec![
            key("Registry"),
            col("Root").range(-1, 3).int16(),
            col("Key")
                .localizable()
                .category(Category::RegPath)
                .string(255),
            col("Name").nullable().localizable().formatted_string(255),
            col("Value").nullable().localizable().formatted_string(0),
            col("Component_").foreign_key("Component", 1).id_string(72),
        ],
        {
            let mut rows = vec![
                vec![
                    s("installed"),
                    n(1),
                    s(identity.registry_key),
                    s("Installed"),
                    s("#1"),
                    s("main"),
                ],
                vec![
                    s("agent_installed"),
                    n(1),
                    s(identity.registry_key),
                    s("AgentInstalled"),
                    s("#1"),
                    s("agent"),
                ],
                vec![
                    s("docs_installed"),
                    n(1),
                    s(identity.registry_key),
                    s("DocsInstalled"),
                    s("#1"),
                    s("docs"),
                ],
            ];
            if english {
                rows.push(vec![
                    s("agent_en_installed"),
                    n(1),
                    s(identity.registry_key),
                    s("AgentEnInstalled"),
                    s("#1"),
                    s("agent_en"),
                ]);
            }
            for language in ["zh", "en"] {
                rows.push(vec![
                    s(format!("language_{language}")),
                    n(1),
                    s(identity.registry_key),
                    s("Language"),
                    s(language),
                    s(format!("lang_{language}")),
                ]);
            }
            rows
        },
    )?;
    // 使用者設定檔裡的資料夾要列在這裡，移除時才會收掉（只收空的）。
    let mut removes = vec![
        vec![s("agent_folder"), s("agent"), NULL, s("AGENTFOLDER"), n(2)],
        vec![s("docs_folder"), s("docs"), NULL, s("DOCSFOLDER"), n(2)],
        vec![s("app_folder"), s("main"), NULL, s("INSTALLFOLDER"), n(2)],
        vec![
            s("programs_folder"),
            s("main"),
            NULL,
            s("ProgramsDir"),
            n(2),
        ],
    ];
    if english {
        removes.push(vec![
            s("agent_en_folder"),
            s("agent_en"),
            NULL,
            s("AGENTENFOLDER"),
            n(2),
        ]);
    }
    // 安裝時（1）先把舊的執行檔移走再複製：開著的 exe 安裝程式移得走（失敗會搬回來），
    // 直接覆寫卻會失敗（錯誤 1310）。
    removes.extend(input.files.iter().map(|file| {
        vec![
            s(format!("old_{}", file_key(&file.name))),
            s("main"),
            s(file_name_column(&file.name)),
            s("INSTALLFOLDER"),
            n(1),
        ]
    }));
    // 換語言（升級或重裝）時收掉另一個名稱的捷徑；只在安裝時（1）。
    for (language, other) in [("zh", identity.shortcut_en), ("en", identity.shortcut)] {
        for (place, directory) in SHORTCUT_PLACES {
            removes.push(vec![
                s(format!("other_{place}_{language}")),
                s(format!("lang_{language}")),
                s(link_name(other)),
                s(directory),
                n(1),
            ]);
        }
    }
    table(
        package,
        "RemoveFile",
        vec![
            key("FileKey"),
            col("Component_").foreign_key("Component", 1).id_string(72),
            col("FileName")
                .nullable()
                .localizable()
                .category(Category::WildCardFilename)
                .string(255),
            id("DirProperty"),
            col("InstallMode").enum_values(&["1", "2", "3"]).int16(),
        ],
        removes,
    )?;

    let target = format!("[#{}]", file_key("tm.exe"));
    table(
        package,
        "Shortcut",
        vec![
            key("Shortcut"),
            col("Directory_").foreign_key("Directory", 1).id_string(72),
            col("Name")
                .localizable()
                .category(Category::Filename)
                .string(128),
            col("Component_").foreign_key("Component", 1).id_string(72),
            col("Target").category(Category::Shortcut).string(72),
            col("Arguments").nullable().formatted_string(255),
            col("Description").nullable().localizable().text_string(255),
            col("Hotkey").nullable().range(0, 32767).int16(),
            col("Icon_").nullable().foreign_key("Icon", 1).id_string(72),
            col("IconIndex").nullable().range(-32767, 32767).int16(),
            col("ShowCmd")
                .nullable()
                .enum_values(&["1", "3", "7"])
                .int16(),
            col("WkDir").nullable().id_string(72),
        ],
        [
            ("zh", identity.shortcut, identity.product_name),
            ("en", identity.shortcut_en, long_name(identity.shortcut_en)),
        ]
        .into_iter()
        .flat_map(|(language, name, description)| {
            SHORTCUT_PLACES.map(|(place, directory)| {
                vec![
                    s(format!("{place}_{language}")),
                    s(directory),
                    s(name),
                    s(format!("lang_{language}")),
                    s(target.clone()),
                    NULL,
                    s(description),
                    NULL,
                    NULL,
                    NULL,
                    NULL,
                    s("INSTALLFOLDER"),
                ]
            })
        })
        .collect(),
    )?;

    // 「已安裝的應用程式」裡的圖示。內容另外寫成 `Icon.tm.ico` 串流。
    table(
        package,
        "Icon",
        vec![key("Name"), col("Data").category(Category::Binary).binary()],
        vec![vec![s(ICON_NAME), Value::Binary]],
    )?;

    let code = identity.upgrade_code();
    let version_column = |name: &str| col(name).primary_key().nullable().text_string(20);
    table(
        package,
        "Upgrade",
        vec![
            col("UpgradeCode")
                .primary_key()
                .category(GUID_CATEGORY)
                .string(38),
            version_column("VersionMin"),
            version_column("VersionMax"),
            col("Language")
                .primary_key()
                .nullable()
                .category(Category::Language)
                .string(255),
            col("Attributes").primary_key().range(0, i32::MAX).int32(),
            col("Remove").nullable().formatted_string(255),
            col("ActionProperty")
                .category(Category::UpperCase)
                .string(72),
        ],
        vec![
            // 比本版舊的：移除。256 = 下限包含、1 = 帶過功能的選擇。
            vec![
                s(code.clone()),
                s("0.0.0"),
                s(version.to_string()),
                NULL,
                n(257),
                NULL,
                s("OLDERVERSIONFOUND"),
            ],
            // 比本版新的：只偵測（2），由 LaunchCondition 擋下。
            vec![
                s(code),
                s(version.to_string()),
                NULL,
                NULL,
                n(2),
                NULL,
                s("NEWERVERSIONDETECTED"),
            ],
        ],
    )?;
    table(
        package,
        "LaunchCondition",
        vec![
            col("Condition")
                .primary_key()
                .category(Category::Condition)
                .string(255),
            col("Description").localizable().formatted_string(255),
        ],
        // 訊息照語言：兩條各只在自己那個語言時擋。
        {
            let chinese = ui::chinese();
            let blocked = "Installed OR NOT NEWERVERSIONDETECTED OR";
            vec![
                vec![s(format!("{blocked} NOT ({chinese})")), s(NEWER_MESSAGE)],
                vec![s(format!("{blocked} ({chinese})")), s(NEWER_MESSAGE_EN)],
            ]
        },
    )?;

    for (name, actions) in sequences() {
        table(
            package,
            name,
            vec![
                key("Action"),
                col("Condition")
                    .nullable()
                    .category(Category::Condition)
                    .string(255),
                col("Sequence").nullable().range(-4, 32767).int16(),
            ],
            actions
                .into_iter()
                .map(|(action, sequence)| {
                    let condition = match action {
                        "RemoveFiles" => s(REMOVE_FILES_WHEN),
                        "LanguageZhDlg" => s(format!("{} AND ({})", ui::ASK, ui::CHINESE_WINDOWS)),
                        "LanguageEnDlg" => {
                            s(format!("{} AND NOT ({})", ui::ASK, ui::CHINESE_WINDOWS))
                        }
                        // 移除照舊：跑完視窗自己關掉。
                        "ExitDlg" => s("NOT REMOVE~=\"ALL\""),
                        _ => NULL,
                    };
                    vec![s(action), condition, n(sequence)]
                })
                .collect(),
        )?;
    }
    ui::write_tables(package, identity)
}

/// 捷徑放的兩個地方。
const SHORTCUT_PLACES: [(&str, &str); 2] = [
    ("start_menu", "ProgramMenuFolder"),
    ("desktop", "DesktopFolder"),
];

fn long_name(name: &'static str) -> &'static str {
    name.split_once('|').map_or(name, |(_, long)| long)
}

/// 捷徑檔在 RemoveFile 表裡的寫法：`短名.LNK|長名.lnk`。
fn link_name(shortcut: &str) -> String {
    let (short, long) = shortcut.split_once('|').unwrap_or((shortcut, shortcut));
    format!("{short}.LNK|{long}.lnk")
}

type Sequence = Vec<(&'static str, i32)>;

fn sequences() -> [(&'static str, Sequence); 5] {
    let execute = vec![
        ("FindRelatedProducts", 25),
        ("AppSearch", 50),
        ("LaunchConditions", 100),
        ("ValidateProductID", 700),
        ("CostInitialize", 800),
        ("FileCost", 900),
        ("CostFinalize", 1000),
        ("MigrateFeatureStates", 1200),
        ("InstallValidate", 1400),
        ("InstallInitialize", 1500),
        ("ProcessComponents", 1600),
        ("UnpublishFeatures", 1800),
        ("RemoveShortcuts", 3200),
        ("RemoveFiles", 3500),
        ("InstallFiles", 4000),
        ("CreateShortcuts", 4500),
        ("RegisterUser", 6000),
        ("RegisterProduct", 6100),
        ("PublishFeatures", 6300),
        ("PublishProduct", 6400),
        // 新版裝好之後才移除舊版。排在前面的話，新版裝到一半失敗時，不提權的安裝
        // 寫不回舊版在 HKLM 的登記（log 是 1401、系統錯誤 5），舊版會變成沒有登記。
        ("InstallExecute", 6500),
        ("RemoveExistingProducts", 6550),
        ("InstallFinalize", 6600),
        ("RemoveRegistryValues", 2600),
        // 一定要排在 RemoveExistingProducts 後面：舊版移除自己的語言元件時會一併刪掉
        // 登錄值 `Language`，新版要在那之後寫。
        ("WriteRegistryValues", 6560),
    ];
    let costing = [
        ("CostInitialize", 800),
        ("FileCost", 900),
        ("CostFinalize", 1000),
    ];
    let end_dialogs = [("ExitDlg", -1), ("UserExitDlg", -2), ("FatalErrorDlg", -3)];
    let mut ui = vec![
        ("FindRelatedProducts", 25),
        ("AppSearch", 50),
        ("LaunchConditions", 100),
        ("ValidateProductID", 700),
        ("MigrateFeatureStates", 1200),
        ("LanguageZhDlg", 1250),
        ("LanguageEnDlg", 1251),
        ("ProgressDlg", 1280),
        ("ExecuteAction", 1300),
    ];
    ui.extend(costing);
    ui.extend(end_dialogs);
    let mut admin = vec![
        ("InstallValidate", 1400),
        ("InstallInitialize", 1500),
        ("InstallAdminPackage", 3900),
        ("InstallFiles", 4000),
        ("InstallFinalize", 6600),
    ];
    admin.extend(costing);
    let mut admin_ui = vec![("ExecuteAction", 1300)];
    admin_ui.extend(costing);
    admin_ui.extend(end_dialogs);
    let advertise = vec![
        ("CostInitialize", 800),
        ("CostFinalize", 1000),
        ("InstallValidate", 1400),
        ("InstallInitialize", 1500),
        ("CreateShortcuts", 4500),
        ("PublishFeatures", 6300),
        ("PublishProduct", 6400),
        ("InstallFinalize", 6600),
    ];
    [
        ("InstallExecuteSequence", execute),
        ("InstallUISequence", ui),
        ("AdminExecuteSequence", admin),
        ("AdminUISequence", admin_ui),
        ("AdvtExecuteSequence", advertise),
    ]
}

/// 讀出 MSI 摘要資訊的 PackageCode（清單與測試用）。
pub fn package_code(msi_bytes: &[u8]) -> io::Result<String> {
    let package = Package::open(Cursor::new(msi_bytes))?;
    package
        .summary_info()
        .uuid()
        .map(braced)
        .ok_or_else(|| io::Error::other("沒有 PackageCode"))
}

/// 測試與清單用：從 MSI 裡把一個串流讀出來。
pub fn read_stream(msi_bytes: &[u8], name: &str) -> io::Result<Vec<u8>> {
    let mut package = Package::open(Cursor::new(msi_bytes))?;
    let mut data = Vec::new();
    package.read_stream(name)?.read_to_end(&mut data)?;
    Ok(data)
}
