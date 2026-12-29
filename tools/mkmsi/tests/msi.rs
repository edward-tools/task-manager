//! 資料表內容、GUID 穩定、同樣輸入產生同樣內容。

use std::io::{Cursor, Read};

use mkmsi::{
    DOCUMENTS, EXECUTABLES, Input, MANUALS, PRODUCT_NAME, Source, Version, agent_component_id,
    build, component_id, docs_component_id, package_code, product_code, read_stream,
    table_stream_name, upgrade_code,
};
use msi::{CodePage, Package, Select, Value};

const V1: Version = Version(1, 0, 0);
const V2: Version = Version(1, 0, 1);

fn sources() -> Vec<Source> {
    EXECUTABLES
        .iter()
        .map(|name| Source {
            name: (*name).to_string(),
            // 大於一個 CAB 資料區塊（32 KB），才驗得到分塊。
            data: name.bytes().cycle().take(100_000).collect(),
        })
        .collect()
}

fn documents() -> Vec<Source> {
    DOCUMENTS
        .iter()
        .map(|name| Source {
            name: (*name).to_string(),
            data: format!("# {name}\n").into_bytes(),
        })
        .collect()
}

fn manuals() -> Vec<Source> {
    MANUALS
        .iter()
        .map(|name| Source {
            name: (*name).to_string(),
            data: format!("<h1>{name}</h1>\n").into_bytes(),
        })
        .collect()
}

fn make(version: Version) -> Vec<u8> {
    build(&Input {
        version,
        files: &sources(),
        documents: &documents(),
        manuals: &manuals(),
        icon: b"\x00\x00\x01\x00icon",
    })
    .unwrap()
}

fn open(bytes: &[u8]) -> Package<Cursor<Vec<u8>>> {
    Package::open(Cursor::new(bytes.to_vec())).unwrap()
}

fn rows(package: &mut Package<Cursor<Vec<u8>>>, table: &str) -> Vec<Vec<String>> {
    package
        .select_rows(Select::table(table))
        .unwrap()
        .map(|row| {
            (0..row.len())
                .map(|i| match &row[i] {
                    Value::Str(s) => s.clone(),
                    Value::Int(n) => n.to_string(),
                    Value::Null => String::new(),
                    Value::Binary => "<binary>".into(),
                })
                .collect()
        })
        .collect()
}

fn property(package: &mut Package<Cursor<Vec<u8>>>, name: &str) -> Option<String> {
    rows(package, "Property")
        .into_iter()
        .find(|row| row[0] == name)
        .map(|row| row[1].clone())
}

fn row<'a>(rows: &'a [Vec<String>], key: &str) -> &'a [String] {
    rows.iter().find(|row| row[0] == key).unwrap()
}

#[test]
fn same_input_gives_same_bytes() {
    assert!(make(V1) == make(V1), "兩次不一樣");
}

#[test]
fn guids_are_stable_and_distinct() {
    // 寫死：這些值一變，舊版就升級不上去、移不掉。
    assert_eq!(upgrade_code(), "{4ED4946B-9A41-5E1B-8F46-186FDEA1E9E9}");
    assert_eq!(component_id(), "{62692391-23CB-56F2-8EE4-6F54564CE386}");
    assert_eq!(product_code(V1), "{98DB8FAD-C455-5E53-865C-C13B24428C52}");
    assert_ne!(component_id(), agent_component_id());
    assert_ne!(docs_component_id(), agent_component_id());
    assert_ne!(docs_component_id(), component_id());
    assert_ne!(product_code(V1), product_code(V2));
    let a = package_code(&make(V1)).unwrap();
    let b = package_code(&make(V2)).unwrap();
    assert_ne!(a, b);
}

#[test]
fn package_code_follows_content() {
    let mut files = sources();
    files[0].data[5] ^= 1;
    let changed = build(&Input {
        version: V1,
        files: &files,
        documents: &documents(),
        manuals: &manuals(),
        icon: b"\x00\x00\x01\x00icon",
    })
    .unwrap();
    assert_ne!(
        package_code(&changed).unwrap(),
        package_code(&make(V1)).unwrap()
    );
}

#[test]
fn summary_information() {
    let bytes = make(V1);
    let package = open(&bytes);
    let summary = package.summary_info();
    assert_eq!(summary.codepage(), CodePage::Windows950);
    assert_eq!(package.database_codepage(), CodePage::Windows950);
    assert_eq!(summary.subject(), Some(PRODUCT_NAME));
    assert_eq!(summary.comments(), Some(PRODUCT_NAME));
    assert_eq!(summary.author(), Some("Edward"));
    assert_eq!(summary.arch(), Some("x64"));
    let languages: Vec<u16> = summary.languages().iter().map(|l| l.id()).collect();
    assert_eq!(languages, [1028]);
    assert_eq!(summary.word_count(), Some(10));
    assert_eq!(summary.page_count(), Some(500));
}

#[test]
fn package_tables() {
    let mut package = open(&make(V1));
    let p = &mut package;
    assert_eq!(property(p, "ProductName").as_deref(), Some("工作管理員 TM"));
    assert_eq!(property(p, "Manufacturer").as_deref(), Some("Edward"));
    assert_eq!(property(p, "ProductLanguage").as_deref(), Some("1028"));
    assert_eq!(property(p, "ALLUSERS"), None);
    assert_eq!(property(p, "MSIINSTALLPERUSER"), None);
    assert_eq!(
        property(p, "MSIRESTARTMANAGERCONTROL").as_deref(),
        Some("DisableShutdown")
    );
    assert_eq!(property(p, "REBOOT").as_deref(), Some("ReallySuppress"));
    assert_eq!(
        property(p, "SecureCustomProperties").as_deref(),
        Some("NEWERVERSIONDETECTED;OLDERVERSIONFOUND")
    );

    let directories = rows(p, "Directory");
    assert_eq!(row(&directories, "ProgramsDir")[1], "LocalAppDataFolder");
    assert_eq!(row(&directories, "INSTALLFOLDER")[1], "ProgramsDir");

    assert_eq!(row(&directories, "AGENTFOLDER")[1], "INSTALLFOLDER");
    assert_eq!(row(&directories, "AGENTFOLDER")[2], "agent");

    // 每個元件（資料夾）：KeyPath 是自己的 HKCU 值（ICE38），資料夾有 RemoveFile（ICE64）。
    let components = rows(p, "Component");
    assert_eq!(components.len(), 3);
    let registry = rows(p, "Registry");
    assert_eq!(registry.len(), 3);
    assert!(registry.iter().all(|r| r[1] == "1"), "只能寫 HKCU");
    let removes = rows(p, "RemoveFile");
    for component in &components {
        assert_eq!(component[3], "260");
        assert_eq!(row(&registry, &component[5])[5], component[0]);
        assert!(
            removes
                .iter()
                .any(|r| r[1] == component[0] && r[3] == component[2] && r[4] == "2")
        );
    }

    // 四個執行檔在複製前先移走（只在安裝時），開著也換得掉。
    let mut moved: Vec<&str> = removes
        .iter()
        .filter(|r| r[4] == "1")
        .map(|r| r[2].rsplit('|').next().unwrap())
        .collect();
    moved.sort_unstable();
    let mut names = EXECUTABLES;
    names.sort_unstable();
    assert_eq!(moved, names);
    // 有人複製回來才移走：移除、沒有指定 REINSTALLMODE、或模式含 p o e d a。
    let sequence = rows(p, "InstallExecuteSequence");
    assert_eq!(
        row(&sequence, "RemoveFiles")[1],
        r#"REMOVE~="ALL" OR NOT REINSTALLMODE OR REINSTALLMODE~><"p" OR REINSTALLMODE~><"o" OR REINSTALLMODE~><"e" OR REINSTALLMODE~><"d" OR REINSTALLMODE~><"a""#
    );

    let shortcuts = rows(p, "Shortcut");
    let mut places: Vec<&str> = shortcuts.iter().map(|r| r[1].as_str()).collect();
    places.sort_unstable();
    assert_eq!(places, ["DesktopFolder", "ProgramMenuFolder"]);
    assert!(shortcuts.iter().all(|r| r[2].ends_with("|工作管理員 TM")));
    let files = rows(p, "File");
    assert_eq!(files.len(), 9);
    assert_eq!(row(&directories, "DOCSFOLDER")[1], "INSTALLFOLDER");
    assert_eq!(row(&directories, "DOCSFOLDER")[2], "docs");
    for (key, name) in [
        ("manual.html", "MANUAL.HTM|使用說明.html"),
        (
            "THIRD_PARTY_LICENSES.html",
            "LICENSES.HTM|THIRD-PARTY-LICENSES.html",
        ),
    ] {
        let file = row(&files, key);
        assert_eq!(file[1], "docs");
        assert_eq!(file[2], name);
        // 伴隨檔：升級時跟著 tm.exe 一起換新。
        assert_eq!((file[4].as_str(), file[5].as_str()), ("tm.exe", ""));
    }
    for (key, name) in [
        ("SKILL.md", "SKILL.md"),
        ("AGENT_GUIDE.md", "AGENTG~1.MD|AGENT-GUIDE.md"),
        ("agent_install.md", "AITOOLS.MD|安裝到AI工具.md"),
    ] {
        let file = row(&files, key);
        assert_eq!(file[1], "agent");
        assert_eq!(file[2], name);
        // 伴隨檔：跟著 tm.exe 的版本換新。
        assert_eq!((file[4].as_str(), file[5].as_str()), ("tm.exe", ""));
    }
}

#[test]
fn upgrade_rules_and_order() {
    let mut package = open(&make(V2));
    let p = &mut package;
    let upgrade = rows(p, "Upgrade");
    assert_eq!(upgrade.len(), 2);
    assert!(upgrade.iter().all(|r| r[0] == upgrade_code()));
    let older = upgrade
        .iter()
        .find(|r| r[6] == "OLDERVERSIONFOUND")
        .unwrap();
    assert_eq!((older[2].as_str(), older[4].as_str()), ("1.0.1", "257"));
    let newer = upgrade
        .iter()
        .find(|r| r[6] == "NEWERVERSIONDETECTED")
        .unwrap();
    assert_eq!((newer[1].as_str(), newer[4].as_str()), ("1.0.1", "2"));
    assert_eq!(
        rows(p, "LaunchCondition")[0][0],
        "Installed OR NOT NEWERVERSIONDETECTED"
    );

    let execute = rows(p, "InstallExecuteSequence");
    let at = |name: &str| row(&execute, name)[2].parse::<i32>().unwrap();
    assert!(at("FindRelatedProducts") < at("LaunchConditions"));
    // 新版整個裝完（InstallExecute）才移除舊版，失敗時舊版原封不動。
    assert!(at("PublishProduct") < at("InstallExecute"));
    assert!(at("InstallExecute") < at("RemoveExistingProducts"));
    assert!(at("RemoveExistingProducts") < at("InstallFinalize"));
    assert!(!rows(p, "AdminExecuteSequence").is_empty());
}

#[test]
fn nothing_beyond_the_spec() {
    let package = open(&make(V1));
    let names: Vec<String> = package.tables().map(|t| t.name().to_string()).collect();
    for banned in [
        "CustomAction",
        "ServiceInstall",
        "Environment",
        "Extension",
        "ProgId",
        "Verb",
        "Class",
    ] {
        assert!(!names.iter().any(|n| n == banned), "有 {banned}");
    }
}

#[test]
fn cabinet_matches_file_table_and_sources() {
    let bytes = make(V1);
    let mut package = open(&bytes);
    let mut files = rows(&mut package, "File");
    files.sort_by_key(|r| r[7].parse::<i32>().unwrap());
    let cabinet = read_stream(&bytes, "product.cab").unwrap();
    let mut cabinet = cab::Cabinet::new(Cursor::new(cabinet)).unwrap();
    let members: Vec<String> = cabinet
        .folder_entries()
        .flat_map(|folder| folder.file_entries())
        .map(|file| file.name().to_string())
        .collect();
    let keys: Vec<String> = files.iter().map(|r| r[0].clone()).collect();
    assert_eq!(members, keys);
    let expected: Vec<Source> = sources()
        .into_iter()
        .chain(documents())
        .chain(manuals())
        .collect();
    assert_eq!(members.len(), expected.len());
    for (member, source) in members.iter().zip(expected) {
        let mut data = Vec::new();
        cabinet
            .read_file(member)
            .unwrap()
            .read_to_end(&mut data)
            .unwrap();
        assert!(data == source.data, "{member} 解出來不一樣");
    }
}

#[test]
fn every_chinese_string_survives_code_page_950() {
    let mut package = open(&make(V1));
    let names: Vec<String> = package.tables().map(|t| t.name().to_string()).collect();
    for name in names {
        for row in rows(&mut package, &name) {
            for cell in row {
                assert!(!cell.contains(['?', '\u{fffd}']), "{name}: {cell}");
            }
        }
    }
}

#[test]
fn double_byte_strings_are_marked() {
    let mut file = cfb::CompoundFile::open(Cursor::new(make(V1))).unwrap();
    let mut read = |table: &str| {
        let mut data = Vec::new();
        file.open_stream(table_stream_name(table))
            .unwrap()
            .read_to_end(&mut data)
            .unwrap();
        data
    };
    let pool = read("_StringPool");
    let data = read("_StringData");
    let mut offset = 0;
    let mut marked = 0;
    for entry in pool[4..].as_chunks::<4>().0 {
        let length = usize::from(u16::from_le_bytes([entry[0], entry[1]]));
        let wide = !data[offset..offset + length].is_ascii();
        assert_eq!(entry[3] & 0x80 != 0, wide);
        marked += usize::from(wide);
        offset += length;
    }
    assert_eq!(offset, data.len());
    assert!(marked > 0);
}

#[test]
fn version_parsing() {
    assert_eq!("1.0.1".parse(), Ok(V2));
    for bad in ["1.0", "1.0.0.0", "256.0.0", "1.0.70000", "a.b.c"] {
        assert!(bad.parse::<Version>().is_err(), "{bad}");
    }
}
