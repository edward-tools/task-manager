//! 工作管理員的型別與規則。這裡不碰 Windows，也不碰畫面。

pub mod action;
pub mod admin;
pub mod alert;
pub mod background_efficiency;
pub mod battery;
pub mod cpu_record;
pub mod curves;
pub mod daylog;
pub mod dump_exit;
pub mod elevated;
pub mod export;
pub mod fake;
pub mod format;
pub mod history;
pub mod hotkey;
pub mod i18n;
pub mod layout;
pub mod model;
pub mod origin;
pub mod power;
pub mod power_requests;
pub mod rate;
pub mod reading;
pub mod redact;
pub mod rows;
pub mod screen;
pub mod search;
pub mod select;
pub mod settings;
pub mod slow;
pub mod source;
pub mod timeline;

pub use action::{ActionError, Actions};
pub use model::*;
pub use reading::Reading;
pub use source::{Source, SourceView};
