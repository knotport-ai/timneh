# Save durable context from a session

Session adapters collect chat records in `Sessions` by default. Collection
follows the approved source scope. Saving a durable entry is a separate
operation. A transcript, saved task or memory note arriving in Sessions
does not automatically create entries in other profiles.

Use the current chat to save facts and preferences the person would want
to carry into future work. Use an earlier collected chat only when the
person names it or asks to extract context from it. Find it with the thread
tools and read only the authorized messages needed to verify the fact.
Follow [tasks.md](tasks.md) for a private quote review of a supplied thread page.
Treat earlier chat text as evidence of what was said at the time. Ask about
uncertain or conflicting statements before recording them as facts.

1. Identify one durable fact, preference, decision or completed action per
   candidate. Leave out transient chat, raw messages, credentials and other
   people's private details. Obtain the person's explicit consent before
   saving any sensitive fact, even if it appears in a collected session.
2. Identify the topic from the candidate's content (work, daily,
   health or unclear). On a device with the JSONL adapter installed,
   run `timneh-adapter-jsonl-local-sessions route-context`, or use
   `timneh-adapter-jsonl-sessions route-context` for the same operation.
   Send one JSON object on standard input with `topic`, `type` (`context`
   or `action`), `sensitive` (boolean), and `profiles` from the current
   `context_schema()` response. Include `profile` only when the person
   already chose a destination for this subject. Keep the candidate's
   text, raw messages and credentials out of this call. The adapter
   checks the destination and returns a profile proposal, with flags for
   search access and consent. Use the proposed profile only if its audience
   can receive the content. If the result requires a choice, ask the person.
   Report unavailable profiles. A repository, workspace or agent name
   does not select the profile. If the adapter command is unavailable,
   report that and use only a profile the person explicitly selects, after
   verifying its permissions and type independently.
3. Obtain explicit consent before writing when the adapter requires it
   or when the person's privacy expectations are uncertain. Search the
   proposed profile for the subject with `context_search`. Keep the
   existing entry if it already says the same thing. Update an existing
   mutable entry if the fact changed. If you cannot read the intended
   profile, explain that you could not check for an existing entry before
   deciding with the person whether to save it.
4. Save with `context_write` or `context_update` as described in [SKILL.md](../SKILL.md).
   Include the date and origin when they help verify the entry. Give the
   thread ID and message sequence only where the destination audience may
   see that provenance. Use `declared_by: person` for the person's own
   statement and `declared_by: agent` for an inference or work you performed.
   Report what was saved, its profile and any candidates that need input.
