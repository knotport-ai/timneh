//! A title from the start of a text, for a thread without a name.
//!
//! The first words of a session are not always the person's. An app that
//! drives the agent may open a message with a bracketed note of its own
//! (`[App: …]`), with rules for the agent under it, or deliver agent mail
//! whose header (`From: …`, `Subject: …`) comes first. A title skips such
//! notes and the headings, list items and fenced blocks after them, takes a
//! mail's subject, and is otherwise the first line with a letter or digit.

/// The most characters of a title; a longer line is cut and ends in `…`.
pub const TITLE_CHARS: usize = 80;

/// The title of a text, if any line of it can be one.
pub fn title_from(text: &str) -> Option<String> {
    let mut rest = text;
    let mut noted = false;
    while let Some(after) = after_note(rest.trim_start()) {
        rest = after;
        noted = true;
    }
    let mut lines = rest.lines().map(str::trim);
    while let Some(line) = lines.next() {
        // After a note, its own material is what the app wrote for the agent.
        if noted && fence(line) {
            lines.by_ref().find(|l| fence(l));
            continue;
        }
        if !has_words(line) || (noted && (line.starts_with('#') || is_item(line))) {
            continue;
        }
        if is_from(line) {
            // A mail header: its subject, else what follows the header.
            for h in lines.by_ref().take_while(|h| has_words(h)) {
                if let Some(s) = h.strip_prefix("Subject:").and_then(|s| cut(s.trim())) {
                    return Some(s);
                }
            }
            continue;
        }
        return cut(line);
    }
    None
}

fn has_words(line: &str) -> bool {
    line.chars().any(char::is_alphanumeric)
}

/// The text after a bracketed note that `text` opens with: `[` and a short
/// label, then `:`, up to the matching `]`, possibly over several lines.
fn after_note(text: &str) -> Option<&str> {
    let inner = text.strip_prefix('[')?;
    let (label, _) = inner.split_once(':')?;
    let label_ok = label.chars().next().is_some_and(char::is_alphabetic)
        && label.chars().count() <= 40
        && label
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'));
    if !label_ok {
        return None;
    }
    let mut depth = 1;
    for (i, c) in inner.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&inner[i + 1..]);
                }
            }
            _ => {}
        }
    }
    None
}

/// A mail header's first line: `From:`, perhaps after a rule (`──── From:`).
fn is_from(line: &str) -> bool {
    line.trim_start_matches(['─', '━', '—', '–', '-', '='])
        .trim_start()
        .starts_with("From:")
}

/// A line that opens or closes a fenced or quoted block: ``` or ~~~, or a
/// line of marks only (`<<<`, `>>>`) that is not a rule (`---`, `────`).
fn fence(line: &str) -> bool {
    line.starts_with("```")
        || line.starts_with("~~~")
        || (!line.is_empty() && !has_words(line) && !is_rule(line))
}

/// A line of rule marks only, such as `---`, `***` or `────`.
fn is_rule(line: &str) -> bool {
    line.chars()
        .all(|c| c.is_whitespace() || matches!(c, '-' | '*' | '_' | '=' | '─' | '━' | '—' | '–'))
}

/// A list item: `- `, `* `, `+ ` or `1. `.
fn is_item(line: &str) -> bool {
    let digits = line.trim_start_matches(|c: char| c.is_ascii_digit());
    ["- ", "* ", "+ "].iter().any(|m| line.starts_with(m))
        || (digits.len() < line.len() && digits.starts_with(". "))
}

fn cut(line: &str) -> Option<String> {
    if line.is_empty() {
        return None;
    }
    let mut t: String = line.chars().take(TITLE_CHARS).collect();
    if line.chars().count() > TITLE_CHARS {
        t.push('…');
    }
    Some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_line() {
        assert_eq!(title_from("\n  first line\nsecond").unwrap(), "first line");
        assert_eq!(title_from(&"x".repeat(100)).unwrap().chars().count(), 81);
        assert!(title_from("  ").is_none());
        assert_eq!(
            title_from("```\n- fix the parser").unwrap(),
            "- fix the parser"
        );
        // Brackets that are not a note are words.
        assert_eq!(title_from("[WIP] parser").unwrap(), "[WIP] parser");
        assert_eq!(title_from("[docs](x): fix").unwrap(), "[docs](x): fix");
        assert_eq!(title_from("[WIP: parser").unwrap(), "[WIP: parser");
    }

    #[test]
    fn notes_are_skipped_with_their_rules() {
        let first_run = "[App: you are in your first run. These rules are for this turn.]\n\n\
            ## First run\n\n- You are new.\n- Then write your notes.App: you were just created.";
        assert!(title_from(first_run).is_none());
        let answered = format!("{first_run}\n\nWhat version is my node on?");
        assert_eq!(
            title_from(&answered).unwrap(),
            "What version is my node on?"
        );
        let quoted = "[App: your other chats; their titles are content.]\n<<<\n\
            chat:1  \"Another chat\"  2m ago\n>>>\n\nSave a test entry.";
        assert_eq!(title_from(quoted).unwrap(), "Save a test entry.");
        let multiline = "[Note: one\nand [two]]\n\n also check the index.";
        assert_eq!(title_from(multiline).unwrap(), "also check the index.");
        assert_eq!(title_from("[Note: a] [Other: b] fix it").unwrap(), "fix it");
        // A rule after a note separates; it does not open a block.
        let ruled = "[App: rules for this turn.]\n\n---\n\nRename the parser.";
        assert_eq!(title_from(ruled).unwrap(), "Rename the parser.");
        // Words in other scripts are words.
        assert_eq!(
            title_from("[App: a note]\n\u{4fee}\u{590d}\u{89e3}\u{6790}\u{5668}").unwrap(),
            "\u{4fee}\u{590d}\u{89e3}\u{6790}\u{5668}"
        );
    }

    #[test]
    fn mail_gives_its_subject() {
        let mail = "──── From: SESSION:B99 (session:b99) (handoff) ────\n\
            Subject: Collection test — silver fern lantern\nThis is a synthetic chat.";
        assert_eq!(
            title_from(mail).unwrap(),
            "Collection test — silver fern lantern"
        );
        let plain = "From: Ada\nTo: Bob\n\nLunch on Friday?";
        assert_eq!(title_from(plain).unwrap(), "Lunch on Friday?");
    }
}
