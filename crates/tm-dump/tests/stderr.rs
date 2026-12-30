//! 錯誤訊息的格式：沒明講要兩種語言時，跟 1.1.2 一樣只有中文。
#![cfg(windows)]

use std::process::Command;

#[test]
fn only_a_caller_that_asks_gets_both_languages() {
    let run = |both: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tm-dump"));
        command.env_remove("TM_DUMP_BOTH");
        if both {
            command.env("TM_DUMP_BOTH", "1");
        }
        String::from_utf8(command.output().unwrap().stderr).unwrap()
    };
    assert_eq!(run(false), "參數不對");
    assert_eq!(run(true), "參數不對\u{1f}Invalid arguments");
}
