//! `fields`：查詢的回覆只留指定的欄位，讓 AI 少讀一點。只在 `tm-ai` 這一邊做，
//! 工作管理員收到的要求跟沒帶一樣；不帶 `fields` 的回覆一個位元組都不動。

use serde_json::{Map, Value};

use crate::service::Answer;

/// 參數名稱。
pub const NAME: &str = "fields";

/// 回覆裡要照欄位切的地方。
enum Shape {
    /// 這幾個鍵底下的清單（或單一物件）每一筆。
    Rows(&'static [&'static str]),
    /// 一個程式：`process` 那一筆；`origin`、`curve` 沒要就不回。
    Process,
    /// 回覆最上層的幾段；時間與 `notes` 一定留著。
    Sections,
}

fn shape(tool: &str) -> Option<Shape> {
    Some(match tool {
        "processes" | "who_locks" => Shape::Rows(&["processes"]),
        "process" => Shape::Process,
        "history" => Shape::Rows(&["points", "point"]),
        "events" => Shape::Rows(&["events"]),
        "security" => Shape::Rows(&["findings"]),
        "ports" => Shape::Rows(&["connections"]),
        "services" => Shape::Rows(&["services"]),
        "startup" => Shape::Rows(&["items"]),
        "performance" | "overview" => Shape::Sections,
        _ => return None,
    })
}

/// 把 `fields` 從檢查過的參數裡拿出來：工作管理員不用知道。
pub fn take(args: &mut Map<String, Value>) -> Vec<String> {
    match args.remove(NAME) {
        Some(Value::Array(list)) => list
            .into_iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

pub fn apply(tool: &str, mut answer: Answer, wanted: &[String]) -> Answer {
    if wanted.is_empty() {
        return answer;
    }
    let (Some(shape), Answer::Data(Value::Object(data))) = (shape(tool), &mut answer) else {
        return answer;
    };
    // 沒開放的回覆只有原因，不能切掉。
    if data.get("status").and_then(Value::as_str) == Some("not_allowed") {
        return answer;
    }
    let has = |name: &str| wanted.iter().any(|w| w == name);
    match shape {
        Shape::Rows(keys) => {
            for key in keys {
                match data.get_mut(*key) {
                    Some(Value::Array(list)) => list.iter_mut().for_each(|r| row(r, wanted)),
                    Some(one) => row(one, wanted),
                    None => {}
                }
            }
            // 出事存證裡的事件只有一個時間 `at_unix_ms`。
            if let Some(Value::Array(list)) =
                data.get_mut("snapshot").and_then(|s| s.get_mut("events"))
            {
                let mut wanted = wanted.to_vec();
                if has("first_unix_ms") || has("last_unix_ms") {
                    wanted.push("at_unix_ms".into());
                }
                list.iter_mut().for_each(|r| row(r, &wanted));
            }
        }
        Shape::Process => {
            if let Some(one) = data.get_mut("process") {
                row(one, wanted);
            }
            data.retain(|key, _| !matches!(key.as_str(), "origin" | "curve") || has(key));
        }
        Shape::Sections => {
            data.retain(|key, _| {
                matches!(key.as_str(), "at_unix_ms" | "notes")
                    || has(key)
                    // 事件只列一部分時，一共幾筆、哪段時間要跟著。
                    || (matches!(key.as_str(), "events_total" | "events_range")
                        && has("events_last_24_hours"))
            });
        }
    }
    answer
}

/// 一筆只留要的欄位；`unavailable` 裡的原因也只留這幾欄的。
fn row(row: &mut Value, wanted: &[String]) {
    let Some(object) = row.as_object_mut() else {
        return;
    };
    object.retain(|key, _| key == "unavailable" || wanted.iter().any(|w| w == key));
    if let Some(why) = object.get_mut("unavailable").and_then(Value::as_object_mut) {
        why.retain(|key, _| wanted.iter().any(|w| w == key));
        if why.is_empty() {
            object.remove("unavailable");
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn cut(tool: &str, data: Value, wanted: &[&str]) -> Value {
        let wanted: Vec<String> = wanted.iter().map(|s| (*s).to_owned()).collect();
        match apply(tool, Answer::Data(data), &wanted) {
            Answer::Data(data) => data,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn rows_keep_only_the_asked_fields_and_their_reasons() {
        let data = json!({"processes": [
            {"pid": 1, "name": "a", "memory_bytes": null, "npu_percent": null,
             "unavailable": {"memory_bytes": "x", "npu_percent": "y"}},
            {"pid": 2, "name": "b", "unavailable": {"npu_percent": "y"}},
        ], "total": 2});
        assert_eq!(
            cut("processes", data.clone(), &["name", "memory_bytes"]),
            json!({"processes": [
                {"name": "a", "memory_bytes": null, "unavailable": {"memory_bytes": "x"}},
                {"name": "b"},
            ], "total": 2})
        );
        assert_eq!(cut("processes", data.clone(), &[]), data);
    }

    #[test]
    fn one_program_and_whole_sections() {
        let one =
            json!({"process": {"pid": 1, "name": "a"}, "origin": {}, "curve": [], "at_unix_ms": 5});
        assert_eq!(
            cut("process", one.clone(), &["name"]),
            json!({"process": {"name": "a"}, "at_unix_ms": 5})
        );
        assert_eq!(
            cut("process", one, &["name", "origin"]),
            json!({"process": {"name": "a"}, "origin": {}, "at_unix_ms": 5})
        );
        let performance = json!({"at_unix_ms": 1, "cpu": {}, "memory": {}, "disks": []});
        assert_eq!(
            cut("performance", performance, &["memory"]),
            json!({"at_unix_ms": 1, "memory": {}})
        );
        let off = json!({"status": "not_allowed", "message": "m"});
        assert_eq!(cut("overview", off.clone(), &["usage"]), off);
    }

    #[test]
    fn totals_stay_with_the_list_and_snapshot_events_are_cut() {
        let overview = json!({"at_unix_ms": 1, "usage": {}, "events_last_24_hours": [],
            "events_total": 9, "events_range": "r"});
        assert_eq!(
            cut("overview", overview, &["events_last_24_hours"]),
            json!({"at_unix_ms": 1, "events_last_24_hours": [],
                "events_total": 9, "events_range": "r"})
        );
        let snapshot = json!({"snapshot": {"id": 1, "events_total": 5, "events_omitted": 4,
            "events": [{"at_unix_ms": 2, "category": "crash", "text": "t"}]}});
        assert_eq!(
            cut("events", snapshot, &["text"]),
            json!({"snapshot": {"id": 1, "events_total": 5, "events_omitted": 4,
                "events": [{"text": "t"}]}})
        );
    }

    /// 有 `fields` 參數的工具才切得到，切得到的都有參數。
    #[test]
    fn the_tools_with_the_parameter_are_the_ones_that_can_be_cut() {
        for tool in &crate::tools::TOOLS {
            let listed = tool.params.iter().any(|p| p.name == NAME);
            assert_eq!(listed, shape(tool.name).is_some(), "{}", tool.name);
        }
    }
}
