//! `job` 的 `wait_seconds`：在用戶端這一邊等。每次都是一個很快回話的 `job` 查詢，
//! 所以等的時候主程式端的其他查詢不受影響，取消也只要不再問下去。

use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::service::{Answer, Ask};

pub const MAX_SECONDS: u64 = 50;
const EVERY: Duration = Duration::from_millis(500);
const CHECK: Duration = Duration::from_millis(50);

/// 這個要求要等多久；`None`：照原本的做法（問一次就回）。
pub fn seconds(ask: &Ask) -> Option<u64> {
    if ask.tool != "job" {
        return None;
    }
    let seconds = ask.args.get("wait_seconds")?.as_u64()?;
    (seconds > 0).then_some(seconds.min(MAX_SECONDS))
}

/// 值得再等：還沒有結果，也不是在等使用者按確認（那要 AI 先開口請他按，立刻回）。
fn unfinished(answer: &Answer) -> bool {
    matches!(answer, Answer::Data(data)
        if data.pointer("/job/status").and_then(Value::as_str) == Some("waiting_user")
            && data.pointer("/job/awaiting_confirmation") != Some(&Value::Bool(true)))
}

/// 送出要求；要等的話問到有結果、時間到或 `cancelled` 為止。
pub fn ask(
    request: &Ask,
    send: &mut impl FnMut(&Ask) -> Answer,
    cancelled: impl Fn() -> bool,
) -> Answer {
    let Some(seconds) = seconds(request) else {
        return send(request);
    };
    let started = Instant::now();
    let limit = Duration::from_secs(seconds);
    let mut answer = send(request);
    // 之後的查詢帶 0：主程式端不把它們一筆一筆記在畫面上。
    let mut again = request.clone();
    again.args.insert("wait_seconds".to_owned(), 0.into());
    while unfinished(&answer) && !cancelled() {
        let left = limit.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        let until = Instant::now() + left.min(EVERY);
        while Instant::now() < until && !cancelled() {
            thread::sleep(CHECK);
        }
        if !cancelled() {
            answer = send(&again);
        }
    }
    answer
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn job(wait: u64) -> Ask {
        Ask {
            tool: "job".into(),
            args: json!({"id": 1, "wait_seconds": wait})
                .as_object()
                .unwrap()
                .clone(),
        }
    }

    fn status(status: &str) -> Answer {
        Answer::Data(json!({"job": {"status": status}}))
    }

    #[test]
    fn it_returns_as_soon_as_there_is_a_result() {
        let mut asked = Vec::new();
        let answer = ask(
            &job(50),
            &mut |a: &Ask| {
                asked.push(a.args["wait_seconds"].clone());
                status(if asked.len() < 3 {
                    "waiting_user"
                } else {
                    "done"
                })
            },
            || false,
        );
        assert_eq!(answer, status("done"));
        assert_eq!(asked, [json!(50), json!(0), json!(0)]);
    }

    #[test]
    fn a_confirmation_on_screen_is_returned_at_once() {
        let asking = Answer::Data(json!({
            "job": {"status": "waiting_user", "awaiting_confirmation": true}
        }));
        let mut asked = 0;
        let started = Instant::now();
        let answer = ask(
            &job(50),
            &mut |_: &Ask| {
                asked += 1;
                asking.clone()
            },
            || false,
        );
        assert_eq!((answer, asked), (asking, 1));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn it_gives_up_at_the_limit_or_when_cancelled() {
        let started = Instant::now();
        let waiting = |_: &Ask| status("waiting_user");
        assert_eq!(
            ask(&job(1), &mut { waiting }, || false),
            status("waiting_user")
        );
        assert!(started.elapsed() >= Duration::from_secs(1));
        let started = Instant::now();
        ask(&job(50), &mut { waiting }, || true);
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(seconds(&job(0)), None);
        assert_eq!(seconds(&job(500)), Some(MAX_SECONDS));
    }
}
