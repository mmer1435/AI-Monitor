use super::*;
const REPLY: &str = "<send_user_message_question_reply>";
pub(super) fn reply_ids(raw: &str) -> Vec<(String, usize)> {
    let Some(body) = raw.trim_start().strip_prefix(REPLY) else {
        return vec![];
    };
    let body = body
        .split("</send_user_message_question_reply>")
        .next()
        .unwrap_or_default();
    if body.len() > 524288 {
        return vec![];
    }
    let Ok(items) = serde_json::from_str::<Vec<V>>(body) else {
        return vec![];
    };
    items
        .iter()
        .filter_map(|v| {
            let key: V = serde_json::from_str(v["questionItemId"].as_str()?).ok()?;
            if key.as_array()?.len() != 3 || key[0] != "request_user_input_async" {
                return None;
            }
            Some((key[1].as_str()?.to_owned(), key[2].as_u64()? as usize))
        })
        .collect()
}
fn close(c: &mut Cursor, call: &str) {
    if !c.j.requests.iter().any(|r| r.id == call) {
        return;
    }
    c.j.resolve(call);
    if call != "async" {
        if c.closed.len() >= 128 {
            c.closed.pop_front();
        }
        c.closed.push_back(hash(call))
    }
}
pub(super) fn apply(c: &mut Cursor, row: &V) {
    let e = &row["payload"];
    let cat = string(&row["type"]);
    if cat == "session_meta" {
        if !c.header {
            c.header = true;
            c.excluded = !e["parent_thread_id"].is_null() && e["parent_thread_id"] != ""
                || e["source"].get("subagent").is_some();
            let sid = id(&e["id"]);
            if !sid.is_empty() {
                c.j.key.sid = sid
            }
        }
        return;
    }
    if !matches!(cat, "event_msg" | "response_item" | "turn_context") {
        return;
    }
    let at = iso(&row["timestamp"]);
    if at <= 0 {
        return;
    }
    let kind = string(&e["type"]);
    let turn = id(&e["turn_id"]);
    if kind == "task_started" {
        if !c.j.begin(seconds(&e["started_at"], at), &turn) {
            return;
        }
        c.work_calls.clear();
        c.closed.clear();
    }
    if !c.j.accepts(at, &turn) {
        return;
    }
    if cat == "turn_context" {
        let model = clean(string(&e["model"]));
        if !model.is_empty() {
            c.j.model = model
        }
        return;
    }
    if matches!(kind, "task_complete" | "turn_aborted") {
        let end = seconds(&e["completed_at"], at);
        if end < c.j.start() {
            return;
        }
        c.j.finish(
            end,
            if kind == "task_complete" {
                Status::Done
            } else {
                Status::Stopped
            },
        );
        if end % 1000 == 0 && (0..1000).contains(&(at - end)) {
            c.j.updated = at
        }
        c.work_calls.clear();
        c.closed.clear();
        return;
    }
    let call = string(&e["call_id"]);
    let call = if call.is_empty() { "async" } else { call };
    c.j.updated = c.j.updated.max(at);
    match kind {
        "token_count" => {
            if let Some(n) = e["info"]["total_token_usage"]["total_tokens"].as_u64() {
                c.j.tokens = Some(n)
            }
        }
        "function_call" | "custom_tool_call" => {
            c.j.tool();
            let name = string(&e["name"]);
            if name == "request_user_input_async" && kind == "function_call" {
                if !c.closed.contains(&hash(call)) {
                    let args = parsed(&e["arguments"]);
                    c.j.request(Request::question(call, at, &args["questions"]))
                }
            } else if !name.is_empty() {
                c.j.work = c.j.work.max(at);
                if call != "async" && call.len() <= 256 {
                    if c.work_calls.len() >= 128 {
                        c.work_calls.pop_front();
                    }
                    c.work_calls.push_back((call.to_owned(), kind.to_owned()))
                }
                if name == "update_plan" {
                    c.j.plan(&parsed(&e["arguments"])["plan"])
                }
            }
        }
        "function_call_output" | "custom_tool_call_output" => {
            c.j.title.clear();
            if let Some(i) = c
                .work_calls
                .iter()
                .position(|(k, n)| k == call && n == kind.trim_end_matches("_output"))
            {
                c.work_calls.remove(i);
                c.j.work = c.j.work.max(at)
            }
            if kind == "function_call_output" && c.j.requests.iter().any(|r| r.id == call) {
                let ack = parsed(&e["output"]);
                if ack["accepted"] == false
                    || ack["cancelled"] == true
                    || ack["canceled"] == true
                    || matches!(
                        string(&ack["status"]),
                        "cancelled" | "canceled" | "rejected"
                    )
                {
                    close(c, call)
                }
            }
        }
        "item_completed" => {
            c.j.title = match string(&e["item"]["type"]) {
                "FileChange" => "正在处理文件",
                "CommandExecution" => "正在执行命令",
                "SubAgentActivity" => "正在协调子任务",
                _ => "",
            }
            .into();
            if !c.j.title.is_empty() {
                c.j.work = c.j.work.max(at)
            }
        }
        "message" if e["role"] == "user" => {
            for item in e["content"].as_array().into_iter().flatten() {
                let text = string(&item["text"]);
                if !text.trim_start().starts_with(REPLY) {
                    continue;
                }
                close(c, "async");
                for (key, index) in reply_ids(text) {
                    if let Some(q) = c.j.requests.iter_mut().find(|q| q.id == key) {
                        q.labels.retain(|(i, _)| *i != index);
                        if q.labels.is_empty() {
                            close(c, &key)
                        }
                    }
                }
            }
        }
        _ => {}
    }
}
