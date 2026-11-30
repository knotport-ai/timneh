//! Cutting a conversation's text into steps.
//!
//! Each content row of the search index covers a range of a conversation's
//! steps and holds two bodies: the person's steps (`user_body`) and the
//! agent's (`agent_body`). A body is the text of each of its steps followed
//! by a newline, and its offsets are a JSON list of `[step, byte offset]`
//! pairs, one per step, where that step's text begins. Steps are numbered
//! across the whole conversation, and a number is never in both lists, so
//! the person's and the agent's steps fall into one order by their number.
//! Numbers in neither list are the agent's own work (tool calls), which the
//! index does not hold; an agent step with no text is also such work.

use std::collections::BTreeMap;

use timneh_adapter_kit::{Value, serde_json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    Person,
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub index: i64,
    pub who: Who,
    pub text: String,
}

/// Why a conversation's steps cannot be read. Never quotes its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bad(pub &'static str);

/// The steps with text in one body. `offsets` is the JSON list of pairs,
/// absent or empty when the body has no steps.
pub fn split(offsets: Option<&[u8]>, body: &[u8], who: Who) -> Result<Vec<Step>, Bad> {
    let pairs: Vec<(i64, usize)> = match offsets.filter(|o| !o.is_empty()) {
        None => Vec::new(),
        Some(o) => {
            let v: Value = serde_json::from_slice(o).map_err(|_| Bad("offsets are not JSON"))?;
            let list = v.as_array().ok_or(Bad("offsets are not a list"))?;
            list.iter()
                .map(|p| {
                    let step = p.get(0).and_then(Value::as_i64);
                    let at = p.get(1).and_then(Value::as_u64);
                    match (step, at, p.as_array().map(Vec::len)) {
                        (Some(s), Some(a), Some(2)) => Ok((s, a as usize)),
                        _ => Err(Bad("an offset is not a [step, byte] pair")),
                    }
                })
                .collect::<Result<_, _>>()?
        }
    };
    if pairs.is_empty() {
        return if body.is_empty() {
            Ok(Vec::new())
        } else {
            Err(Bad("text without offsets"))
        };
    }
    if pairs[0].1 != 0 {
        return Err(Bad("text before the first offset"));
    }
    let mut out = Vec::new();
    for (i, &(index, start)) in pairs.iter().enumerate() {
        let end = pairs.get(i + 1).map_or(body.len(), |p| p.1);
        if end <= start || end > body.len() {
            return Err(Bad("offsets out of order or past the text"));
        }
        let mut seg = &body[start..end];
        if let Some(rest) = seg.strip_suffix(b"\n") {
            seg = rest;
        }
        let text = std::str::from_utf8(seg).map_err(|_| Bad("an offset splits a character"))?;
        if !text.trim().is_empty() {
            out.push(Step {
                index,
                who,
                text: text.to_string(),
            });
        }
    }
    Ok(out)
}

/// The steps of all chunks, in step order.
pub fn merge(chunks: impl IntoIterator<Item = Vec<Step>>) -> Result<Vec<Step>, Bad> {
    let mut by_index: BTreeMap<i64, Step> = BTreeMap::new();
    for s in chunks.into_iter().flatten() {
        if let Some(old) = by_index.get(&s.index)
            && *old != s
        {
            return Err(Bad("two steps have the same number"));
        }
        by_index.insert(s.index, s);
    }
    Ok(by_index.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(steps: &[Step]) -> Vec<(i64, Who, &str)> {
        steps
            .iter()
            .map(|s| (s.index, s.who, s.text.as_str()))
            .collect()
    }

    #[test]
    fn bodies_into_steps_in_order() {
        let user = split(
            Some(b"[[0,0],[7,13]]"),
            "Two lines,\nA\nNext \u{4f60}\u{597d}\n".as_bytes(),
            Who::Person,
        )
        .unwrap();
        let agent = split(
            Some(b"[[4,0],[5,6],[6,7]]"),
            b"Hello\n\nDone.\n",
            Who::Agent,
        )
        .unwrap();
        let all = merge([user, agent]).unwrap();
        assert_eq!(
            texts(&all),
            vec![
                (0, Who::Person, "Two lines,\nA"),
                (4, Who::Agent, "Hello"),
                (6, Who::Agent, "Done."),
                (7, Who::Person, "Next \u{4f60}\u{597d}"),
            ]
        );
    }

    #[test]
    fn damage_is_refused() {
        assert_eq!(split(None, b"", Who::Agent), Ok(Vec::new()));
        assert_eq!(split(Some(b""), b"", Who::Agent), Ok(Vec::new()));
        for (offsets, body) in [
            (&b"nope"[..], &b"x\n"[..]),
            (b"[[0,0],[1,9]]", b"x\ny\n"),
            (b"[[0,2]]", b"x\ny\n"),
            (b"[[0,0],[1,0]]", b"x\ny\n"),
            (b"[[0]]", b"x\n"),
        ] {
            assert!(split(Some(offsets), body, Who::Agent).is_err());
        }
        assert!(split(None, b"x\n", Who::Agent).is_err());
        // An offset inside a character.
        assert!(split(Some(b"[[0,0],[1,2]]"), "\u{4f60}\n".as_bytes(), Who::Agent).is_err());
        let a = split(Some(b"[[3,0]]"), b"a\n", Who::Person).unwrap();
        let b = split(Some(b"[[3,0]]"), b"b\n", Who::Agent).unwrap();
        assert!(merge([a.clone(), b]).is_err());
        assert_eq!(merge([a.clone(), a]).unwrap().len(), 1);
    }
}
