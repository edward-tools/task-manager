//! 翻譯格式：分鐘補零、單數、英文兩句之間的空格。

use tm_core::i18n::{Lang, append, en, pin, zh};

#[test]
fn remaining_time_pads_the_minutes() {
    assert_eq!(zh::perf::value::card_remaining(2, 5), "剩 2:05");
    assert_eq!(en::perf::value::card_remaining(2, 5), "2:05 left");
}

#[test]
fn english_uses_the_singular_for_one() {
    assert_eq!(
        en::app::actions::confirm_end_many(1),
        "Do you want to end this process?"
    );
    assert!(en::app::actions::tree_members("x", 1).ends_with("1 process will end:"));
    assert!(en::app::actions::tree_members("x", 2).ends_with("2 processes will end:"));
    assert!(en::win::history::timed_out(1, 0, "").contains("0 of 1 network connection."));
}

#[test]
fn english_sentences_are_separated_and_chinese_ones_are_not() {
    for (lang, joined) in [(Lang::Zh, "甲。乙"), (Lang::En, "A. B")] {
        let _pin = pin(lang);
        let (first, second) = if lang == Lang::Zh {
            ("甲。", "乙")
        } else {
            ("A.", "B")
        };
        let mut text = String::new();
        append(&mut text, first);
        append(&mut text, second);
        assert_eq!(text, joined);
    }
}
