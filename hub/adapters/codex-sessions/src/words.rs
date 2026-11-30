//! Separating what the person typed from what the program added, and
//! turning items into record fields.
//!
//! A `UserMessage` item holds the client's input parts unchanged. Clients
//! put their context (the IDE's active file, selection and open tabs,
//! references to other chats) into the same text part as the typed words,
//! before the heading `## My request for Codex:`; every Codex surface shows
//! only what follows the heading. Instructions and environment text that
//! Codex itself adds are written as separate lines, not into the item.

use timneh_adapter_kit::{Value, serde_json};

/// The heading before the person's words when a client added context.
pub const REQUEST_HEADING: &str = "## My request for Codex:";

/// Openings of text that Codex adds as context. None should occur in a
/// person's item; a part that starts with one is dropped all the same.
const CONTEXT_MARKERS: &[&str] = &[
    "# agents.md instructions",
    "<user_instructions>",
    "<environment_context>",
    "<skill>",
    "<user_shell_command>",
    "<turn_aborted>",
    "<subagent_notification>",
    "<codex_internal_context",
    "<agent_message_board_notification>",
    "<external_",
    "<recommended_plugins>",
    "<hook_prompt",
    "<image_resize_notice>",
    ">>> transcript start",
    ">>> approval request start",
];

const REPLY_OPEN: &str = "<send_user_message_question_reply>";
const REPLY_CLOSE: &str = "</send_user_message_question_reply>";

/// What a person's item says.
#[derive(Debug, Clone, PartialEq)]
pub struct Typed {
    pub text: Option<String>,
    pub attachments: usize,
}

fn starts_with_marker(text: &str) -> bool {
    let t = text.trim_start().to_lowercase();
    CONTEXT_MARKERS.iter().any(|m| t.starts_with(m))
}

/// `[@Title](thread://id)` written back as `@Title`.
fn unlink_tasks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("[@") {
        let after = &rest[i + 1..];
        let found = after.find("](thread://").and_then(|close| {
            let tail = &after[close + 11..];
            tail.find(')').map(|end| (close, close + 11 + end + 1))
        });
        match found {
            Some((close, end)) if !after[..close].contains('\n') => {
                out.push_str(&rest[..i]);
                out.push_str(&after[..close].replace("\\]", "]").replace("\\\\", "\\"));
                rest = &after[end..];
            }
            _ => {
                out.push_str(&rest[..i + 2]);
                rest = &rest[i + 2..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The words the person typed in a `UserMessage` item's `content`.
pub fn typed_words(content: &Value) -> Typed {
    let parts = content.as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut text = String::new();
    let mut attachments = 0;
    for p in parts {
        match p.get("type").and_then(Value::as_str) {
            Some("text") => {
                let t = p.get("text").and_then(Value::as_str).unwrap_or("");
                if !starts_with_marker(t) {
                    text.push_str(t);
                }
            }
            Some("image" | "local_image" | "audio" | "local_audio") => attachments += 1,
            _ => {}
        }
    }
    let mut t = text.trim();
    if t.starts_with("<heartbeat>") && t.ends_with("</heartbeat>") {
        // An automation's turn, not typed.
        return Typed {
            text: None,
            attachments,
        };
    }
    if let Some((_, after)) = t.rsplit_once(REQUEST_HEADING) {
        t = after.trim();
    }
    let mut words = if t.starts_with(REPLY_OPEN) && t.ends_with(REPLY_CLOSE) {
        answers(&t[REPLY_OPEN.len()..t.len() - REPLY_CLOSE.len()])
    } else {
        t.to_string()
    };
    // Standard input piped into `codex exec` is appended; it was not typed.
    if words.ends_with("</stdin>")
        && let Some(i) = words.rfind("\n\n<stdin>\n")
    {
        words.truncate(i);
    }
    let words = unlink_tasks(words.trim());
    Typed {
        text: (!words.trim().is_empty()).then(|| words.trim().to_string()),
        attachments,
    }
}

/// The answers in a reply to an agent's questions.
fn answers(body: &str) -> String {
    let Ok(v) = serde_json::from_str::<Value>(body.trim()) else {
        return String::new();
    };
    let list = match v {
        Value::Array(a) => a,
        other => vec![other],
    };
    list.iter()
        .filter_map(|a| a.get("answer").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The text of an `AgentMessage` item.
pub fn agent_text(item: &Value) -> Option<String> {
    let parts = item.get("content")?.as_array()?;
    let text: String = parts
        .iter()
        .filter(|p| {
            matches!(
                p.get("type").and_then(Value::as_str),
                Some("Text" | "text" | "output_text")
            )
        })
        .filter_map(|p| p.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("");
    (!text.trim().is_empty()).then_some(text)
}

/// The plain text of a message between agents.
pub fn agent_message_text(payload: &Value) -> Option<String> {
    let parts = payload.get("content")?.as_array()?;
    let text: String = parts
        .iter()
        .filter(|p| p.get("type").and_then(Value::as_str) == Some("input_text"))
        .filter_map(|p| p.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("");
    (!text.trim().is_empty()).then_some(text)
}

fn duration_ms(item: &Value) -> Option<i64> {
    let d = item.get("duration")?;
    if let Some(ms) = d.as_i64() {
        return Some(ms);
    }
    let secs = d.get("secs")?.as_i64()?;
    let nanos = d.get("nanos").and_then(Value::as_i64).unwrap_or(0);
    Some(secs * 1000 + nanos / 1_000_000)
}

fn status_outcome(status: Option<&str>) -> &'static str {
    match status {
        Some("completed") => "ok",
        Some("failed" | "errored") => "error",
        Some("declined") => "declined",
        Some("interrupted") => "interrupted",
        Some("in_progress" | "inProgress") => "no_result",
        None => "ok",
        Some(_) => "other",
    }
}

/// The `data` of an activity for a tool-call item: the tool's name and
/// outcome, never its arguments, command line, output or diff.
pub fn activity_data(item: &Value) -> Option<Value> {
    let s = |k: &str| item.get(k).and_then(Value::as_str);
    let mut d = serde_json::Map::new();
    let (tool, outcome) = match s("type")? {
        "CommandExecution" => {
            let exit = item.get("exit_code").and_then(Value::as_i64);
            if let Some(e) = exit {
                d.insert("exit_code".into(), e.into());
            }
            let o = match (s("status"), exit) {
                (Some("completed"), Some(e)) if e != 0 => "error",
                (st, _) => status_outcome(st),
            };
            ("command".to_string(), o)
        }
        "McpToolCall" => {
            if let Some(server) = s("server") {
                d.insert("server".into(), server.into());
            }
            let failed = item.pointer("/result/isError").and_then(Value::as_bool) == Some(true);
            let o = if failed {
                "error"
            } else {
                status_outcome(s("status"))
            };
            (s("tool").unwrap_or("mcp").to_string(), o)
        }
        "FileChange" => {
            let files = item
                .get("changes")
                .and_then(Value::as_object)
                .map(|m| m.len())
                .unwrap_or(0);
            d.insert("files".into(), files.into());
            ("file_change".to_string(), status_outcome(s("status")))
        }
        "DynamicToolCall" => {
            let o = match item.get("success").and_then(Value::as_bool) {
                Some(false) => "error",
                _ => status_outcome(s("status")),
            };
            (
                s("tool")
                    .or(s("name"))
                    .unwrap_or("dynamic_tool")
                    .to_string(),
                o,
            )
        }
        "CollabAgentToolCall" => (
            s("tool").unwrap_or("agent_tool").to_string(),
            status_outcome(s("status")),
        ),
        "WebSearch" => ("web_search".to_string(), "ok"),
        "ImageView" => ("image_view".to_string(), "ok"),
        "ImageGeneration" => ("image_generation".to_string(), status_outcome(s("status"))),
        "Extension" => {
            let tool = match s("kind") {
                Some("web.search") => "web_search",
                Some("clock.sleep") => "sleep",
                Some("image_gen.generation") => "image_generation",
                _ => "extension",
            };
            (tool.to_string(), status_outcome(s("status")))
        }
        _ => return None,
    };
    d.insert("tool".into(), tool.into());
    d.insert("outcome".into(), outcome.into());
    if let Some(ms) = duration_ms(item) {
        d.insert("duration_ms".into(), ms.max(0).into());
    }
    Some(Value::Object(d))
}

#[cfg(test)]
mod tests {
    use super::*;
    use timneh_adapter_kit::json;

    fn typed(parts: Value) -> Option<String> {
        typed_words(&parts).text
    }

    #[test]
    fn plain_words() {
        assert_eq!(
            typed(json!([{"type": "text", "text": " fix the tests "}])).unwrap(),
            "fix the tests"
        );
    }

    #[test]
    fn ide_context_is_cut() {
        let t = "# Context from my IDE setup:\n\n## Active file: a.rs\n\n## Open tabs:\n- a.rs: a.rs\n\n## My request for Codex:\nrename it";
        assert_eq!(
            typed(json!([{"type": "text", "text": t}])).unwrap(),
            "rename it"
        );
        // Split over parts, joined without a separator first.
        let parts = json!([
            {"type": "local_image", "path": "x"},
            {"type": "text", "text": "# Context from my IDE setup:\n## My req"},
            {"type": "text", "text": "uest for Codex:\nok"},
            {"type": "skill", "name": "s", "path": "p"}]);
        let w = typed_words(&parts);
        assert_eq!(w.text.as_deref(), Some("ok"));
        assert_eq!(w.attachments, 1);
    }

    #[test]
    fn added_and_automatic_text() {
        assert_eq!(
            typed(
                json!([{"type": "text", "text": "<environment_context>x</environment_context>"}])
            ),
            None
        );
        assert_eq!(
            typed(
                json!([{"type": "text", "text": "<heartbeat>\n  <automation_id>a</automation_id>\n</heartbeat>"}])
            ),
            None
        );
        let piped = "summarize\n\n<stdin>\nlots of data\n</stdin>";
        assert_eq!(
            typed(json!([{"type": "text", "text": piped}])).unwrap(),
            "summarize"
        );
        let reply = "<send_user_message_question_reply>\n[{\"answer\":\"yes\",\"question\":\"q?\",\"questionItemId\":\"i\"}]\n</send_user_message_question_reply>";
        assert_eq!(
            typed(json!([{"type": "text", "text": reply}])).unwrap(),
            "yes"
        );
        let linked = "see [@Old work](thread://abc) please";
        assert_eq!(
            typed(json!([{"type": "text", "text": linked}])).unwrap(),
            "see @Old work please"
        );
    }

    #[test]
    fn activities() {
        let cmd = json!({"type": "CommandExecution", "command": ["secret"], "status": "completed", "exit_code": 2, "duration": {"secs": 1, "nanos": 500000000}});
        let d = activity_data(&cmd).unwrap();
        assert_eq!(
            d,
            json!({"tool": "command", "outcome": "error", "exit_code": 2, "duration_ms": 1500})
        );
        let mcp = json!({"type": "McpToolCall", "server": "s", "tool": "t", "arguments": {"a": 1}, "status": "completed", "result": {"isError": true}});
        assert_eq!(activity_data(&mcp).unwrap()["outcome"], "error");
        assert!(activity_data(&json!({"type": "Reasoning"})).is_none());
    }
}
