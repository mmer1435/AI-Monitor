use super::*;
pub(super) fn apply(c: &mut Cursor, v: &V) {
    let ty = string(&v["type"]);
    let d = &v["data"];
    if ty == "session" && v["delegationDepth"].as_u64().unwrap_or_default() > 0 {
        c.excluded = true;
        return;
    }
    if !matches!(
        ty,
        "session"
            | "turn/start"
            | "turn/end"
            | "model/selection"
            | "request/context"
            | "assistant/message"
            | "step/start"
            | "step/end"
            | "approval/asked"
            | "approval/decided"
            | "tool/call"
            | "tool/result"
            | "todo/write"
            | "llm/retry"
            | "llm/retry-started"
    ) {
        return;
    }
    let seq = v["seq"].as_i64();
    if let Some(n) = seq {
        if n <= c.seq {
            return;
        }
        c.seq = n
    }
    let at = timestamp(&v["time"]);
    let turn = id(&d["turn"]);
    let j = &mut c.j;
    if ty == "model/selection" && (j.start() == 0 || j.end > 0) {
        if at >= j.end {
            c.selected = Some((at, turn, clean(string(&d["model"]))))
        }
        return;
    }
    if ty == "turn/start" {
        if !j.begin(at, &turn) {
            return;
        }
        if let Some((t, target, m)) = c.selected.take() {
            if t <= at && (target.is_empty() || target == turn) {
                j.model = m
            }
        }
    }
    if !j.accepts(at, &turn) {
        return;
    }
    j.updated = j.updated.max(at);
    match ty {
        "model/selection" | "request/context" => {
            let m = clean(string(&d["model"]));
            if !m.is_empty() {
                j.model = m
            }
        }
        "assistant/message" if seq.is_some() && !turn.is_empty() && turn == j.key.turn => {
            j.add_usage(d["usage"]["totalTokens"].as_u64())
        }
        "turn/end" => j.finish(
            at,
            match string(&d["reason"]["kind"]) {
                "completed" => Status::Done,
                "aborted" | "interrupted" => Status::Stopped,
                "error" => Status::Failed,
                _ => Status::Unknown,
            },
        ),
        "tool/call" => {
            j.tool();
            if d["name"] == "ask_user_question" {
                j.request(Request::question(
                    string(&d["callId"]),
                    at,
                    &parsed(&d["arguments"])["questions"],
                ))
            }
        }
        "step/start" | "tool/result" => {
            j.state = Status::Run;
            j.title.clear();
            if ty == "tool/result" {
                j.resolve(string(&d["message"]["toolCallId"]))
            }
        }
        "llm/retry" | "llm/retry-started" => j.state = Status::Retry,
        "approval/asked" => j.request(Request::approval(&id(&d["id"]), at, string(&d["toolName"]))),
        "approval/decided" => j.resolve(&id(&d["id"])),
        "todo/write" => j.plan(&d["todos"]),
        _ => {}
    }
}
