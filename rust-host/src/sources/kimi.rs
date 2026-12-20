use super::*;
pub(super) fn apply(c: &mut Cursor, v: &V) {
    let at = timestamp(&v["time"]);
    if at <= 0 {
        return;
    }
    let ty = string(&v["type"]);
    let actor = id(&v["agentId"]);
    let turn = id(&v["turnId"]);
    if ty == "turn.prompt" && c.owner.is_empty() {
        c.owner = actor.clone()
    }
    if !c.owner.is_empty() && !actor.is_empty() && actor != c.owner {
        return;
    }
    let j = &mut c.j;
    if ty == "turn.prompt" && !j.begin(at, &turn) {
        return;
    }
    let model = || {
        clean(
            v["model"]
                .as_str()
                .or(v["modelAlias"].as_str())
                .unwrap_or(""),
        )
    };
    if ty == "profile.bind" && j.start() == 0 {
        j.model = model()
    }
    if !j.accepts(at, &turn) {
        return;
    }
    j.updated = j.updated.max(at);
    if matches!(ty, "usage.record" | "llm.request" | "profile.bind") {
        let m = model();
        if !m.is_empty() {
            j.model = m
        }
    }
    let key = id(&v["id"]);
    match ty {
        "turn.ended" => j.finish(
            at,
            match string(&v["reason"]) {
                "completed" => Status::Done,
                "failed" => Status::Failed,
                "cancelled" => Status::Stopped,
                _ => Status::Unknown,
            },
        ),
        "context.append_loop_event" => match string(&v["event"]["type"]) {
            "tool.call" => j.tool(),
            "tool.result" => j.title.clear(),
            _ => {}
        },
        "usage.record" => {
            if let Some(map) = v["usage"].as_object() {
                for n in map.values() {
                    j.add_usage(n.as_u64())
                }
            }
        }
        "interaction.request" => match string(&v["kind"]) {
            "approval" => j.request(Request::approval(
                &key,
                at,
                string(&v["request"]["toolName"]),
            )),
            "question" | "choice" | "ask_user" => {
                j.request(Request::question(&key, at, &v["request"]["questions"]))
            }
            _ => {}
        },
        "interaction.resolved" => j.resolve(&key),
        "tools.update_store" if v["key"] == "todo" => j.plan(&v["value"]),
        _ => {}
    }
}
