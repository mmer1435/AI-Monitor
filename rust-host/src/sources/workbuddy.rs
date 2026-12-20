//! Only the project event files are inputs. Do not open the application DB.
use super::*;
pub(super) fn apply(c: &mut Cursor, e: &V) {
    let ty = string(&e["type"]);
    let time = timestamp(&e["timestamp"]);
    let j = &mut c.j;
    let sid = id(&e["sessionId"]);
    if time == 0 || !sid.is_empty() && sid != j.key.sid {
        return;
    }
    let info = &e["providerData"];
    let mut turn = id(&info["conversationRequestId"]);
    if ty == "message" && e["role"] == "user" {
        if info["startsNewUserRequest"] != false && j.begin(time, &turn) {
            c.track = Default::default();
            c.usage.clear();
            c.usage_limit = false
        }
        return;
    }
    if ty == "acp-terminal-state" {
        for field in ["rootRequestId", "requestId"] {
            let n = id(&e[field]);
            if !n.is_empty() {
                turn = n;
                break;
            }
        }
    }
    if !j.accepts(time, &turn) {
        return;
    }
    j.updated = j.updated.max(time);
    if !turn.is_empty()
        && turn == j.key.turn
        && (ty == "reasoning" || ty == "message" && e["role"] == "assistant")
    {
        let name = clean(string(&info["model"]));
        if !name.is_empty() {
            j.model = name
        }
        let uid = string(&e["id"]);
        if ty == "message" && !uid.trim().is_empty() && !c.usage_limit {
            if let Some(n) = info["usage"]["totalTokens"]
                .as_u64()
                .filter(|n| *n <= i64::MAX as u64)
            {
                if c.usage.insert(hash(uid)) {
                    if c.usage.len() > 512 {
                        c.usage_limit = true;
                        j.tokens = None
                    } else {
                        j.add_usage(Some(n))
                    }
                }
            }
        }
    }
    let key = string(&e["callId"]);
    match ty {
        "acp-terminal-state" => j.finish(
            time,
            match string(&e["stopReason"]) {
                "end_turn" => Status::Done,
                "cancelled" => Status::Stopped,
                "error" | "failed" => Status::Failed,
                _ => Status::Unknown,
            },
        ),
        "function_call" => {
            j.tool();
            match string(&e["name"]) {
                "AskUserQuestion" => j.request(Request::question(
                    key,
                    time,
                    &parsed(&e["arguments"])["questions"],
                )),
                "TaskCreate" | "TaskUpdate" => c.track.call(key, e, time),
                _ => {}
            }
        }
        "function_call_result" => {
            j.resolve(key);
            let out = &e["output"];
            let obj = parsed(out);
            let text = if e["status"] != "completed" {
                ""
            } else {
                obj["text"].as_str().or(out.as_str()).unwrap_or_default()
            };
            c.track.receipt(key, text);
            c.track.steps(j);
            j.title.clear()
        }
        _ => {}
    }
}
