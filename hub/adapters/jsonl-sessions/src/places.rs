use std::path::Path;

use timneh_adapter_kit::filecursor::{FileCursor, Plan};
use timneh_adapter_kit::lines::{self, Resume};
use timneh_adapter_kit::{Collect, Error, StartedBy, Thread, Value, json, time};

use super::{CURSOR_WITH_TRANSCRIPT_PLACE, Session, Source, StorageKind, messages};

pub(super) fn restore(
    call: &mut Collect,
    source: &Source,
    sessions: &[Session],
    cursor: &mut FileCursor,
) -> Result<(), Error> {
    for session in sessions {
        if call.stopping() {
            return Ok(());
        }
        if !matches!(session.kind, StorageKind::Transcript)
            || source
                .workspaces
                .get(&session.workspace)
                .is_some_and(|workspace| workspace.place.is_some())
        {
            continue;
        }
        let existing = match cursor.plan(&session.key.id) {
            Plan::Skip => None,
            Plan::Continue(state) => Some(state),
            Plan::Start => continue,
        };
        let end = existing.as_ref().map_or(u64::MAX, |state| state.offset);
        let cutoff = source
            .local
            .as_ref()
            .and_then(|scope| scope.created_after_ms);
        if end > 0
            && let Some(place) = earlier_place(call, &session.path, end, cutoff)?
        {
            if let Some(mut state) = existing {
                if !state.extra.is_object() {
                    state.extra = json!({});
                }
                state.extra["place"] = json!(place);
                cursor.keep(&session.key.id, state);
            }
            let mut thread = Thread::new(&session.key.id, StartedBy::Person);
            thread.started_by = None;
            thread.place = Some(place);
            call.thread(&thread)?;
        }
    }
    if !call.stopping() {
        cursor.extra = json!({"transcript_place": CURSOR_WITH_TRANSCRIPT_PLACE});
    }
    Ok(())
}

fn earlier_place(
    call: &Collect,
    path: &Path,
    end: u64,
    mut cutoff: Option<i64>,
) -> Result<Option<String>, Error> {
    let source_error = |_| Error::source("could not read a session transcript");
    let Resume::Continue(mut reader) = lines::open_at(path, 0, "").map_err(source_error)? else {
        return Err(Error::source("could not read a session transcript"));
    };
    let mut row = Vec::new();
    while reader.pos() < end && !call.stopping() {
        if reader.next_line(&mut row).map_err(source_error)?.is_none() || reader.pos() > end {
            break;
        }
        let Ok(value) = timneh_adapter_kit::serde_json::from_slice::<Value>(&row) else {
            continue;
        };
        let Some(message) = messages::read(&value) else {
            continue;
        };
        // Future-only sources can have a cursor position for a file they
        // skipped. Check its first visible message as during capture.
        if cutoff.take().is_some_and(|cutoff| {
            message
                .at
                .as_deref()
                .and_then(time::parse_rfc3339_ms)
                .is_some_and(|at| at < cutoff)
        }) {
            break;
        }
        if let Some(cwd) = value["cwd"].as_str().filter(|cwd| super::valid_place(cwd)) {
            return Ok(Some(cwd.to_owned()));
        }
    }
    Ok(None)
}
