//! 畫面切成 English：AI 的回覆仍是中文，畫面上看到的照畫面語言。
//! 自己一個測試程式：畫面語言是整個行程共用的。

mod common;

use std::sync::Arc;

use common::*;
use serde_json::{Value, json};
use tm_ai::service::{ActionState, Answer, Event};
use tm_core::fake::FakeActions;
use tm_core::i18n::{self, Lang};
use tm_core::model::Role;

fn chinese(text: &str) -> bool {
    text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

#[test]
fn replies_stay_chinese_while_the_screen_is_english() {
    i18n::set(Lang::En);
    let world = Shared::default();
    let mut child = process(101, 12, "chrome.exe", 1.0);
    Arc::make_mut(&mut child.info).role = Some(Role::Child(text(i18n::code::RENDERER)));
    world.lock().unwrap().processes = vec![process(100, 11, "busy.exe", 50.0), child];
    let fake = Arc::new(FakeActions::new());
    let events = Events::default();
    let service = service(&world, fake, &events);
    service.set_ask_first(true);

    // 沒做成：回覆中文，畫面上的原因英文。
    let gone = service.handle(&ask(
        "end_process",
        json!({"pid": 999, "created_filetime": "1"}),
    ));
    let Answer::Error { message, .. } = gone else {
        panic!("{gone:?}");
    };
    assert!(chinese(&message), "{message}");
    let seen = events.lock().unwrap().clone();
    assert!(seen.iter().any(|event| matches!(
        event,
        Event::Action { what, state: ActionState::Failed(why), .. }
            if what == "End PID 999" && !chinese(why)
    )));

    // 要確認的：確認窗英文，回覆中文。
    events.lock().unwrap().clear();
    let waiting = service.handle(&ask(
        "end_process",
        json!({"pid": 100, "created_filetime": "11"}),
    ));
    let Answer::Data(waiting) = waiting else {
        panic!("{waiting:?}");
    };
    let message = waiting["job"]["message"].as_str().unwrap();
    assert!(chinese(message), "{message}");
    assert_eq!(waiting["job"]["target"], "結束 busy（PID 100）");
    let job = waiting["job"]["id"].as_u64().unwrap();
    let asked = events.lock().unwrap().iter().find_map(|event| match event {
        Event::Confirm {
            what,
            title,
            body,
            confirm,
            ..
        } => Some((what.clone(), title.clone(), body.clone(), *confirm)),
        _ => None,
    });
    let (what, title, body, confirm) = asked.expect("要跳確認窗");
    assert_eq!(what, "End busy (PID 100)");
    assert_eq!(title, "AI request: End busy (PID 100)?");
    assert!(!chinese(&body), "{body}");
    assert_eq!(confirm, "Allow");

    events.lock().unwrap().clear();
    service.answer(job, false);
    assert!(events.lock().unwrap().iter().any(|event| matches!(
        event,
        Event::Action { state: ActionState::Failed(why), .. } if !chinese(why)
    )));
    let done = service.handle(&ask("job", json!({"id": job})));
    let Answer::Data(done) = done else {
        panic!("{done:?}");
    };
    let message = done["job"]["message"].as_str().unwrap();
    assert!(chinese(message), "{message}");
    assert_ne!(done["job"]["error"], Value::Null);
    // 瀏覽器子程序：角色名稱跟著那一邊的語言，確認窗不能夾中文。
    events.lock().unwrap().clear();
    let waiting = service.handle(&ask(
        "end_process",
        json!({"pid": 101, "created_filetime": "12"}),
    ));
    let Answer::Data(waiting) = waiting else {
        panic!("{waiting:?}");
    };
    let target = waiting["job"]["target"].as_str().unwrap();
    assert!(chinese(target.trim_start_matches("結束")), "{target}");
    let title = events.lock().unwrap().iter().find_map(|event| match event {
        Event::Confirm { what, title, .. } => Some(format!("{what} / {title}")),
        _ => None,
    });
    let title = title.expect("要跳確認窗");
    assert!(!chinese(&title), "{title}");
    // 畫面語言沒有被 AI 要求改掉。
    assert_eq!(i18n::lang(), Lang::En);
}
