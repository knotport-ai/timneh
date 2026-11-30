//! One pass over the conversation index: every conversation changed since
//! the cursor, read again, and its steps not written yet.

use timneh_adapter_kit::sqlite::Store;
use timneh_adapter_kit::{
    Collect, Error, Projects, Record, Role, Sensitivity, Since, StartedBy, Thread, log, since,
};

use crate::cursor::Cursor;
use crate::rows::{self, Chunk, Conversation};
use crate::steps::{self, Bad, Step, Who};

/// Conversations read in one read transaction.
const GROUP: usize = 32;

pub struct Settings {
    pub children: bool,
    pub exclude: Vec<String>,
    pub since: Option<Since>,
}

impl Settings {
    fn excluded(&self, place: Option<&str>) -> bool {
        let Some(place) = place else { return false };
        self.exclude.iter().any(|e| {
            let e = e.trim_end_matches('/');
            place == e
                || place
                    .strip_prefix(e)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
    }
}

/// The start of a text, for a title: the first line, at most 80 characters.
fn title_from(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let mut t: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        t.push('\u{2026}');
    }
    Some(t)
}

fn place_of(c: &Conversation) -> Option<String> {
    c.workspace.as_deref().and_then(rows::place)
}

/// The thread line of a conversation. When it began is not kept.
fn thread_of(c: &Conversation, steps: &[Step], projects: &Projects) -> Thread {
    let by = if c.parent.is_some() {
        StartedBy::Agent
    } else {
        StartedBy::Person
    };
    let mut t = Thread::new(&c.id, by);
    t.title = c.title.clone().or_else(|| {
        steps
            .iter()
            .find(|s| s.who == Who::Person)
            .and_then(|s| title_from(&s.text))
    });
    t.place = place_of(c);
    t.project = t.place.as_deref().and_then(|p| projects.of_folder(p));
    t.client = Some("antigravity".into());
    t.parent = c.parent.clone().filter(|p| *p != c.id);
    t
}

/// The time of a step, when the index keeps it: the last thing the person
/// said and the last step have one; no other step does.
fn when(c: &Conversation, s: &Step) -> Option<String> {
    match (&c.last_input, &c.last_step) {
        (Some((n, at)), _) if *n == s.index && s.who == Who::Person => Some(at.clone()),
        (_, Some((n, at))) if *n == s.index => Some(at.clone()),
        _ => None,
    }
}

pub struct Reader<'a> {
    pub store: &'a Store,
    pub settings: &'a Settings,
    pub projects: &'a Projects,
}

enum Done {
    All,
    Stopped,
}

impl Reader<'_> {
    /// Reads what changed since `cursor` and moves it. Returns true when it
    /// stopped before the end (the limit, or asked to stop).
    pub fn pass(&self, cursor: &mut Cursor, call: &mut Collect) -> Result<bool, Error> {
        let all = self.store.read(rows::conversations)?;
        let wanted: Vec<Conversation> = all
            .into_iter()
            .filter(|c| cursor.conversations.wants(&c.id, c.modified))
            .collect();
        let mut bad = 0;
        for group in wanted.chunks(GROUP) {
            if call.stopping() || call.full() {
                return Ok(true);
            }
            let chunks: Vec<Vec<Chunk>> = self.store.read(|db| {
                group
                    .iter()
                    .map(|c| {
                        if self.included(c) {
                            rows::chunks(db, &c.id)
                        } else {
                            Ok(Vec::new())
                        }
                    })
                    .collect()
            })?;
            for (c, chunks) in group.iter().zip(chunks) {
                if self.included(c) {
                    match steps_of(&chunks) {
                        Ok(steps) => {
                            if let Done::Stopped = self.write(c, &steps, cursor, call)? {
                                return Ok(true);
                            }
                        }
                        Err(_) => bad += 1,
                    }
                }
                cursor.conversations.note(&c.id, c.modified);
            }
        }
        if bad > 0 {
            log(format!(
                "{bad} conversations have step offsets that do not fit their text; they are left out"
            ));
        }
        Ok(false)
    }

    fn included(&self, c: &Conversation) -> bool {
        (self.settings.children || c.parent.is_none())
            && !self.settings.excluded(place_of(c).as_deref())
    }

    /// Writes the steps of `c` after the last one written before.
    fn write(
        &self,
        c: &Conversation,
        steps: &[Step],
        cursor: &mut Cursor,
        call: &mut Collect,
    ) -> Result<Done, Error> {
        let after = cursor.written_up_to(&c.id, steps);
        let known = cursor.knows(&c.id);
        let new: Vec<&Step> = steps
            .iter()
            .filter(|s| after.is_none_or(|a| s.index > a))
            .collect();
        let Some(last) = steps.last().map(|s| s.index) else {
            return Ok(Done::All);
        };
        let kept: Vec<(&Step, Option<String>)> = new
            .iter()
            .map(|s| (*s, when(c, s)))
            .filter(|(_, at)| !since::skips(self.settings.since, at.as_deref()))
            .collect();
        if kept.is_empty() && !known {
            cursor.wrote(&c.id, steps, last, c.modified);
            return Ok(Done::All);
        }
        if !call.thread_written(&c.id) {
            call.thread(&thread_of(c, steps, self.projects))?;
        }
        let mut through = after;
        for s in new {
            if let Some((_, at)) = kept.iter().find(|(k, _)| k.index == s.index) {
                if call.stopping() || call.full() {
                    if let Some(t) = through {
                        cursor.wrote(&c.id, steps, t, c.modified);
                    }
                    return Ok(Done::Stopped);
                }
                call.record(record(c, s, at.clone()))?;
            }
            through = Some(s.index);
        }
        cursor.wrote(&c.id, steps, last, c.modified);
        Ok(Done::All)
    }
}

fn steps_of(chunks: &[Chunk]) -> Result<Vec<Step>, Bad> {
    let mut parts = Vec::new();
    for ch in chunks {
        parts.push(steps::split(
            ch.user_offsets.as_deref(),
            &ch.user_body,
            Who::Person,
        )?);
        parts.push(steps::split(
            ch.agent_offsets.as_deref(),
            &ch.agent_body,
            Who::Agent,
        )?);
    }
    steps::merge(parts)
}

fn record(c: &Conversation, s: &Step, at: Option<String>) -> Record {
    let role = match s.who {
        // In a conversation another agent started, that agent speaks first.
        Who::Person if c.parent.is_some() => Role::Peer,
        Who::Person => Role::Person,
        Who::Agent => Role::Agent,
    };
    let mut r = Record::message(format!("{}:{}", c.id, s.index), role, &s.text)
        .thread(&c.id)
        .seq(s.index)
        .sensitivity(Sensitivity::Normal);
    r.occurred_at = at;
    r
}
