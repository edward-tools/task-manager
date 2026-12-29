//! 快速鍵。`Table` 是清單的鍵盤環境；輸入框有焦點時單鍵不作用。

use gpui_kit::*;

pub const APP: &str = "Tm";
pub const TABLE: &str = "Table";
/// 選單與對話框。
pub const OVERLAY: &str = "Overlay";

actions!(
    tm,
    [
        CursorUp,
        CursorDown,
        CursorHome,
        CursorEnd,
        PageUp,
        PageDown,
        ExtendUp,
        ExtendDown,
        ExtendHome,
        ExtendEnd,
        SelectAll,
        ExpandRow,
        CollapseRow,
        ToggleRow,
        ClearSelection,
        OpenMenu,
        EndTask,
        FocusSearch,
        RefreshNow,
        OpenManual,
        CopyPage,
        NextPage,
        PreviousPage,
        DismissOverlay,
        ConfirmOverlay,
    ]
);

pub fn bind(cx: &mut App) {
    let table = Some(TABLE);
    cx.bind_keys([
        KeyBinding::new("up", CursorUp, table),
        KeyBinding::new("down", CursorDown, table),
        KeyBinding::new("home", CursorHome, table),
        KeyBinding::new("end", CursorEnd, table),
        KeyBinding::new("pageup", PageUp, table),
        KeyBinding::new("pagedown", PageDown, table),
        KeyBinding::new("shift-up", ExtendUp, table),
        KeyBinding::new("shift-down", ExtendDown, table),
        KeyBinding::new("shift-home", ExtendHome, table),
        KeyBinding::new("shift-end", ExtendEnd, table),
        KeyBinding::new("ctrl-a", SelectAll, table),
        KeyBinding::new("right", ExpandRow, table),
        KeyBinding::new("left", CollapseRow, table),
        KeyBinding::new("enter", ToggleRow, table),
        KeyBinding::new("escape", ClearSelection, table),
        KeyBinding::new("shift-f10", OpenMenu, table),
        KeyBinding::new("menu", OpenMenu, table),
        KeyBinding::new("delete", EndTask, table),
        KeyBinding::new("ctrl-f", FocusSearch, Some(APP)),
        KeyBinding::new("f5", RefreshNow, Some(APP)),
        KeyBinding::new("f1", OpenManual, Some(APP)),
        KeyBinding::new("ctrl-c", CopyPage, Some(APP)),
        KeyBinding::new("ctrl-tab", NextPage, Some(APP)),
        KeyBinding::new("ctrl-shift-tab", PreviousPage, Some(APP)),
        KeyBinding::new("escape", DismissOverlay, Some(OVERLAY)),
        // 危險的對話框 Enter 是取消，其他是確定。
        KeyBinding::new("enter", ConfirmOverlay, Some(OVERLAY)),
    ]);
}
