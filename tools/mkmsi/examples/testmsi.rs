//! 安裝測試用的安裝包：身分跟正式版完全不同（GUID、名稱、資料夾、登錄值、捷徑），
//! 裝它碰不到使用者裝著的正式版。正式打包不經過這裡。
//!
//! `testmsi <版本> <exe 資料夾> <agent 資料夾> <手冊.html> <授權.html> <tm.ico> <輸出.msi> [英文手冊.html]`

use std::path::Path;

use mkmsi::{
    EXECUTABLES, Identity, Input, MANUALS, OPTIONAL_MANUALS, Source, build_as, document_names,
};
use uuid::Uuid;

const TEST: Identity = Identity {
    namespace: Uuid::from_u128(0x5b0d_7a52_3c1e_4f0a_9b77_1e2d_8c64_a913),
    product_name: "TM 安裝測試",
    folder: "TMTEST~1|TaskManagerTmTest",
    shortcut: "TMTEST|TM 安裝測試",
    shortcut_en: "TMTESTEN|TM setup test",
    registry_key: "Software\\TaskManagerTmTest",
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [
        version,
        exe_dir,
        agent_dir,
        manual,
        licenses,
        icon,
        out,
        english @ ..,
    ] = args.as_slice()
    else {
        return Err(
            "用法：testmsi <版本> <exe 資料夾> <agent 資料夾> <手冊> <授權> <tm.ico> <輸出.msi> [英文手冊]"
                .into(),
        );
    };
    let manuals: Vec<Source> = [manual, licenses]
        .into_iter()
        .zip(MANUALS)
        .chain(english.iter().zip(OPTIONAL_MANUALS))
        .map(|(path, name)| {
            Ok(Source {
                name: name.to_string(),
                data: std::fs::read(path)?,
            })
        })
        .collect::<std::io::Result<_>>()?;
    let sources = |dir: &str, names: &[&str]| -> std::io::Result<Vec<Source>> {
        names
            .iter()
            .map(|name| {
                Ok(Source {
                    name: (*name).to_string(),
                    data: std::fs::read(Path::new(dir).join(name))?,
                })
            })
            .collect()
    };
    let msi = build_as(
        &Input {
            version: version.parse()?,
            files: &sources(exe_dir, &EXECUTABLES)?,
            documents: &sources(agent_dir, &document_names(Path::new(agent_dir)))?,
            manuals: &manuals,
            icon: &std::fs::read(icon)?,
        },
        &TEST,
    )?;
    std::fs::write(out, msi)?;
    println!(
        "{}\nProductCode {}\nUpgradeCode {}",
        out,
        TEST.product_code(version.parse()?),
        TEST.upgrade_code()
    );
    Ok(())
}
