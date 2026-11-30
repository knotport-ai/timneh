use timneh_adapter_kit::{Role, Value, time};

pub struct Message<'a> {
    pub id: &'a str,
    pub role: Role,
    pub text: String,
    pub at: Option<String>,
}

pub fn in_progress(value: &Value) -> bool {
    value["type"] == "message"
        && value["role"] == "assistant"
        && matches!(
            value["status"].as_str(),
            Some("in_progress" | "streaming" | "pending")
        )
}

fn visible(text: &str) -> Option<&str> {
    let mut text = text.trim();
    if let Some((before, wrapped)) = text.split_once("<user_query>") {
        let (query, after) = wrapped.split_once("</user_query>")?;
        if before.trim().is_empty() || before.trim_start().starts_with("<system-reminder") {
            if after.trim().is_empty() || after.trim_start().starts_with("<system-reminder") {
                text = query.trim();
            } else {
                return None;
            }
        }
    }
    let reserved = [
        "<system-reminder",
        "<conversation_history_summary",
        "<long_text_quote",
    ];
    (!text.is_empty() && !reserved.iter().any(|tag| text.contains(tag))).then_some(text)
}

pub fn read(value: &Value) -> Option<Message<'_>> {
    if value["type"] != "message" || in_progress(value) {
        return None;
    }
    let id = value["id"].as_str().filter(|id| !id.trim().is_empty())?;
    let metadata = &value["providerData"];
    if metadata["isMeta"] == true
        || metadata["isCompactInternal"] == true
        || metadata["compactType"].is_string()
        || metadata["scheduledTaskTrigger"].is_object()
    {
        return None;
    }
    let (role, field) = match value["role"].as_str()? {
        "user" => (Role::Person, "input_text"),
        "assistant" => (Role::Agent, "output_text"),
        _ => return None,
    };
    let text = match &value["content"] {
        Value::String(text) => visible(text)?.to_string(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|block| block["type"] == field || block["type"] == "text")
            .filter_map(|block| block["text"].as_str().and_then(visible))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    };
    if text.is_empty() {
        return None;
    }
    let stamp = &value["timestamp"];
    let at = stamp
        .as_i64()
        .filter(|ms| (0..=253_402_300_799_999).contains(ms))
        .map(time::rfc3339_ms)
        .or_else(|| {
            stamp
                .as_str()
                .filter(|s| time::parse_rfc3339_ms(s).is_some())
                .map(str::to_owned)
        });
    Some(Message { id, role, text, at })
}

#[cfg(test)]
mod tests {
    use super::*;
    use timneh_adapter_kit::json;

    #[test]
    fn only_visible_text_blocks() {
        let row = json!({
            "type": "message", "id": "m1", "role": "user", "timestamp": 1760000000000_i64,
            "content": [
                {"type": "input_text", "text": "<system-reminder>hidden</system-reminder>\n<user_query>visible</user_query>"},
                {"type": "input_image", "text": "attachment"},
                {"type": "input_text", "text": "second paragraph"}
            ]
        });
        let msg = read(&row).unwrap();
        assert_eq!(msg.text, "visible\nsecond paragraph");
        assert_eq!(msg.role, Role::Person);
        assert!(msg.at.is_some());
    }

    #[test]
    fn internal_and_unfinished_records_are_excluded() {
        let mut row = json!({
            "type": "message", "id": "m2", "role": "assistant",
            "content": [{"type": "output_text", "text": "completed reply"}],
            "status": "streaming"
        });
        assert!(in_progress(&row));
        assert!(read(&row).is_none());
        row["status"] = json!("completed");
        assert_eq!(read(&row).unwrap().text, "completed reply");
        row["providerData"] = json!({"isCompactInternal": true});
        assert!(read(&row).is_none());
        row["providerData"] = Value::Null;
        row["type"] = json!("function_call");
        assert!(read(&row).is_none());
    }
}
