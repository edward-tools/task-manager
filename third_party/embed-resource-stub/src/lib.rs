//! 只給本專案用的空替身（不是上游 embed-resource 的程式）。
//!
//! 唯一的使用者是 gpui 0.3.0 的 build.rs，用它嵌入 gpui.manifest.xml。
//! 這裡什麼都不做，資訊清單改由 `crates/tm-app/build.rs` 嵌入
//! （內容含 gpui 原本那份的全部設定，另加 UTF-8）。
//! 升級 gpui 時要重新比對它的 `resources/windows/`。

use std::path::Path;

pub struct ParamsIncludeDirs<T>(pub T);

pub struct CompilationResult;

impl CompilationResult {
    pub fn manifest_required(self) -> Result<(), ()> {
        Ok(())
    }
}

pub fn compile<R: AsRef<Path>, P>(_resource_file: R, _params: P) -> CompilationResult {
    CompilationResult
}
