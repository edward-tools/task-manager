//! `tm-ai`：AI 工具經具名管道使用工作管理員。
//!
//! - `tools`：工具、參數、錯誤代碼的唯一清單；命令列、MCP、說明文件都照它。
//! - `service`：主程式端處理要求（資料來源與動作由外面給，可以全用假的測）。
//! - `server`、`client`、`wire`：管道兩端。
//! - `mcp`、`docs`：給 AI 工具的兩個面。
//! - `language`：`tm-ai` 用哪個語言（跟工作管理員的畫面同一套順序）。
//!
//! 這支程式本身沒有任何權限：所有事都是工作管理員做，「AI 連線」沒開就什麼都不能做。

pub mod docs;
pub mod feed;
pub mod fields;
pub mod mcp;
pub mod service;
pub mod tools;
pub mod wait;

#[cfg(windows)]
pub mod client;
#[cfg(windows)]
pub mod language;
/// Windows 顯示語言與安裝時選的語言：跟畫面用同一份程式。
#[cfg(windows)]
#[path = "../../tm-win/src/locale.rs"]
mod locale;
#[cfg(windows)]
pub mod server;
#[cfg(windows)]
pub mod wire;
