//! Local routing for a proposed context entry. This command never reads chat
//! files or writes to a node. Its caller identifies the subject and provides
//! the destination profiles from the current node's context schema.

use std::io::{self, Read};

use timneh_adapter_kit::{Value, json, serde_json};

const MAX_INPUT: usize = 64 * 1024;

pub fn dispatch() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("route-context") {
        return;
    }
    let result = if args.next().is_none() {
        let mut input = Vec::new();
        if io::stdin()
            .take((MAX_INPUT + 1) as u64)
            .read_to_end(&mut input)
            .is_ok()
            && input.len() <= MAX_INPUT
        {
            serde_json::from_slice(&input).map_or_else(|_| invalid(), |value| route(&value))
        } else {
            invalid()
        }
    } else {
        invalid()
    };
    println!("{result}");
    std::process::exit(if result["status"] == "invalid_input" {
        2
    } else {
        0
    });
}

fn invalid() -> Value {
    json!({"status": "invalid_input"})
}

fn route(input: &Value) -> Value {
    let Some(topic) = input["topic"].as_str() else {
        return invalid();
    };
    let suggested = match topic {
        "work" => Some("Work"),
        "daily" => Some("Daily"),
        "health" => Some("Health"),
        "unclear" => None,
        _ => return invalid(),
    };
    let Some(kind @ ("context" | "action")) = input["type"].as_str() else {
        return invalid();
    };
    let Some(sensitive) = input["sensitive"].as_bool() else {
        return invalid();
    };
    let Some(profiles) = input["profiles"].as_array() else {
        return invalid();
    };
    let target = match &input["profile"] {
        Value::Null => suggested,
        Value::String(profile) if !profile.is_empty() => Some(profile.as_str()),
        _ => return invalid(),
    };
    let Some(target) = target else {
        return json!({"status": "choose_profile"});
    };
    let profile = profiles.iter().find(|p| p["name"] == target);
    let available = profile.filter(|p| {
        p["write"] == true
            && p.get("types").is_some_and(|types| {
                types.is_null()
                    || types
                        .as_array()
                        .is_some_and(|types| types.contains(&json!(kind)))
            })
    });
    if target.eq_ignore_ascii_case("Sessions") || available.is_none() {
        return json!({"status": "profile_unavailable", "profile": target});
    }
    json!({
        "status": "proposed",
        "profile": target,
        "can_search": available.is_some_and(|p| p["read"] == true),
        "requires_consent": sensitive || topic == "health" || target.eq_ignore_ascii_case("Health")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subject_routes_to_available_profiles_and_requires_consent_for_health() {
        let mut input = json!({
            "topic": "daily", "type": "context", "sensitive": false,
            "profiles": [
                {"name": "Work", "read": true, "write": true, "types": null},
                {"name": "Daily", "read": true, "write": true, "types": ["context"]},
                {"name": "Health", "read": false, "write": true, "types": null},
                {"name": "Sessions", "read": true, "write": true, "types": null}
            ]
        });
        assert_eq!(
            route(&input),
            json!({"status": "proposed", "profile": "Daily",
                                         "can_search": true, "requires_consent": false})
        );
        input["type"] = json!("action");
        assert_eq!(route(&input)["status"], "profile_unavailable");
        input["topic"] = json!("health");
        assert_eq!(
            route(&input),
            json!({"status": "proposed", "profile": "Health",
                                         "can_search": false, "requires_consent": true})
        );
        input["profile"] = json!("Work");
        assert_eq!(route(&input)["requires_consent"], true);
        input["topic"] = json!("unclear");
        input["profile"] = Value::Null;
        assert_eq!(route(&input)["status"], "choose_profile");
        input["profile"] = json!("Sessions");
        assert_eq!(route(&input)["status"], "profile_unavailable");
    }
}
