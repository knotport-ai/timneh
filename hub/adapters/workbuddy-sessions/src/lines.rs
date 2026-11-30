//! What one WorkBuddy line is, judged from its fields alone.
//!
//! A session file holds one JSON object per line, told apart by `type`:
//! `session-meta`, `message` (with `role` `user` or `assistant`),
//! `function_call`, `function_call_result`, `ai-title` and
//! `file-history-snapshot`. Messages keep their words in `content`, a list
//! of blocks with `type` `input_text` (the person) or `output_text` (the
//! agent) and `text`.

use timneh_adapter_kit::{Value, time};

/// Blocks the program adds to a person's turn around what they typed.
const ADDED_BLOCKS: &[&str] = &[
    "system-reminder",
    "conversation_history_summary",
    "long_text_quote",
];

/// The wrapper around what the person typed, when the program added text.
const QUERY_OPEN: &str = "<user_query>";
const QUERY_CLOSE: &str = "</user_query>";

pub fn s<'v>(v: &'v Value, k: &str) -> Option<&'v str> {
    v.get(k).and_then(Value::as_str)
}

/// The line's time, as the kit writes times: `timestamp` is milliseconds
/// since the epoch, or an RFC 3339 time.
pub fn when(v: &Value) -> Option<String> {
    let t = v.get("timestamp")?;
    t.as_i64()
        .filter(|ms| (0..=253_402_300_799_999).contains(ms))
        .map(time::rfc3339_ms)
        .or_else(|| t.as_str().and_then(time::normalize))
}

/// An agent's message that is still being written.
pub fn in_progress(v: &Value) -> bool {
    s(v, "type") == Some("message")
        && s(v, "role") == Some("assistant")
        && matches!(
            s(v, "status"),
            Some("in_progress" | "streaming" | "pending")
        )
}

/// A message the program wrote for itself: an internal prompt, a summary
/// that replaces history, or the prompt of a scheduled run.
pub fn internal(v: &Value) -> bool {
    let p = v.get("providerData").unwrap_or(&Value::Null);
    p.get("isMeta").and_then(Value::as_bool) == Some(true)
        || p.get("isCompactInternal").and_then(Value::as_bool) == Some(true)
        || p.get("compactType").is_some_and(Value::is_string)
        || scheduled(v)
}

/// The prompt of a scheduled run.
pub fn scheduled(v: &Value) -> bool {
    v.pointer("/providerData/scheduledTaskTrigger")
        .is_some_and(Value::is_object)
}

/// An agent's message that only reports a failed request.
pub fn failed_reply(v: &Value) -> bool {
    let p = v.get("providerData").unwrap_or(&Value::Null);
    p.get("error").is_some_and(|e| !e.is_null())
        || p.get("skipRun").and_then(Value::as_bool) == Some(true)
}

/// `text` without the blocks the program adds. An added block that is
/// never closed hides the rest of the text.
fn without_added(text: &str) -> String {
    let mut out = text.to_string();
    for tag in ADDED_BLOCKS {
        let open = format!("<{tag}");
        let close = format!("</{tag}>");
        while let Some(i) = out.find(&open) {
            match out[i..].find(&close) {
                Some(j) => out.replace_range(i..i + j + close.len(), ""),
                None => out.truncate(i),
            }
        }
    }
    out
}

/// What a person typed in one block: the text inside the query wrappers
/// when the program added any, else the block without added blocks.
fn typed(text: &str) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if text.contains(QUERY_OPEN) {
        let mut rest = text;
        while let Some((_, after)) = rest.split_once(QUERY_OPEN) {
            let (query, tail) = after.split_once(QUERY_CLOSE).unwrap_or((after, ""));
            parts.push(without_added(query).trim().to_string());
            rest = tail;
        }
    } else {
        parts.push(without_added(text).trim().to_string());
    }
    parts.retain(|p| !p.is_empty());
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// The text blocks of `content` of the given block type, joined.
fn blocks(content: &Value, kind: &str, person: bool) -> Option<String> {
    let texts: Vec<&str> = match content {
        Value::String(t) => vec![t.as_str()],
        Value::Array(a) => a
            .iter()
            .filter(|b| matches!(s(b, "type"), Some(t) if t == kind || t == "text"))
            .filter_map(|b| s(b, "text"))
            .collect(),
        _ => Vec::new(),
    };
    let kept: Vec<String> = texts
        .into_iter()
        .filter_map(|t| {
            if person {
                typed(t)
            } else {
                let t = t.trim();
                (!t.is_empty()).then(|| t.to_string())
            }
        })
        .collect();
    (!kept.is_empty()).then(|| kept.join("\n\n"))
}

/// The words a person typed in a `user` message, if any.
pub fn person_words(v: &Value) -> Option<String> {
    if s(v, "role") != Some("user") || internal(v) {
        return None;
    }
    blocks(v.get("content")?, "input_text", true)
}

/// The words of an `assistant` message, if any.
pub fn agent_words(v: &Value) -> Option<String> {
    if s(v, "role") != Some("assistant") || internal(v) || failed_reply(v) {
        return None;
    }
    blocks(v.get("content")?, "output_text", false)
}

/// True when a `function_call_result` reports a failure.
pub fn tool_failed(v: &Value) -> bool {
    let r = v
        .pointer("/providerData/toolResult")
        .unwrap_or(&Value::Null);
    !matches!(s(v, "status"), None | Some("completed"))
        || r.get("error").is_some_and(|e| !e.is_null())
        || r.pointer("/rawResponse/is_error").and_then(Value::as_bool) == Some(true)
}

/// The start of a text, for a title: the first line, at most 80 characters.
pub fn title_from(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let mut t: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        t.push('\u{2026}');
    }
    Some(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use timneh_adapter_kit::json;

    fn user(text: &str) -> Value {
        json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": text}]})
    }

    #[test]
    fn what_the_person_typed() {
        let wrapped = user(
            "<system-reminder>\nadded\n</system-reminder>\n<user_query>\nfix it\n</user_query>",
        );
        assert_eq!(person_words(&wrapped).as_deref(), Some("fix it"));
        assert_eq!(
            person_words(&user("plain words")).as_deref(),
            Some("plain words")
        );
        let trailing = user("words\n<system-reminder>added</system-reminder>");
        assert_eq!(person_words(&trailing).as_deref(), Some("words"));
        assert!(person_words(&user("<system-reminder>only added")).is_none());
        let mut meta = user("<user_query>x</user_query>");
        meta["providerData"] = json!({"isMeta": true});
        assert!(person_words(&meta).is_none());
        let mut timed = user("<user_query>x</user_query>");
        timed["providerData"] = json!({"scheduledTaskTrigger": {"id": "t"}});
        assert!(person_words(&timed).is_none());
    }

    #[test]
    fn what_the_agent_said() {
        let reply = json!({"type": "message", "role": "assistant", "status": "completed",
            "content": [{"type": "output_text", "text": "done"}, {"type": "reasoning", "text": "hidden"}]});
        assert_eq!(agent_words(&reply).as_deref(), Some("done"));
        let mut failed = reply.clone();
        failed["providerData"] = json!({"error": {"message": "x"}, "skipRun": true});
        assert!(agent_words(&failed).is_none());
        let mut writing = reply;
        writing["status"] = json!("streaming");
        assert!(in_progress(&writing));
    }

    #[test]
    fn tool_outcomes_and_times() {
        assert!(!tool_failed(&json!({"status": "completed"})));
        assert!(tool_failed(&json!({"status": "incomplete"})));
        assert!(tool_failed(
            &json!({"status": "completed", "providerData": {"toolResult": {"rawResponse": {"is_error": true}}}})
        ));
        assert_eq!(
            when(&json!({"timestamp": 1_767_603_600_000_i64})).as_deref(),
            Some("2026-01-05T09:00:00.000Z")
        );
        assert!(when(&json!({"timestamp": "soon"})).is_none());
        assert_eq!(title_from("\n  first\nsecond").as_deref(), Some("first"));
    }
}
