//! `tm-dump.exe` 的結束代碼（失敗原因的文字寫在 stderr）。

pub const OTHER: i32 = 1;
pub const GONE: i32 = 2;
pub const REPLACED: i32 = 3;
pub const ACCESS: i32 = 4;
pub const DISK_FULL: i32 = 5;
pub const EXISTS: i32 = 6;
