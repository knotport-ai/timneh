# Find what another agent is doing

For a question such as "What task is my other agent working on right now?",
use Timneh first, regardless of the language or whether the other app is
on this machine. A general question about what is active also starts here.
Use [tasks.md](tasks.md) for a named checkpoint or a saved task list. The person's
node covers their authorized profiles, machines and workspaces. These
lookups are read-only. For a request about what is running now, check
authorized status metadata from the requested host when available. For
"all active sessions", follow every page the status source supports and
report which hosts it covers and any partial results.

Interpret an imprecise follow-up such as “check the activation in Codex
through Timneh” in light of the preceding conversation. After a question
about agent activity, call `thread_list(source, since, purpose, limit)`
with `source` set to `codex-sessions` and a recent time window. Omit `query`,
`project` and `place` for that broad request. For setup activation, check
the named client's connection and collection status using [collecting.md](collecting.md)
and [client-host.md](../references/client-host.md). Ask which meaning the person intends if the preceding
conversation does not resolve it.

1. Discover the matching native MCP tools, then invoke them directly. Tool
   discovery alone does not check access or return activity. Check
   `context_schema()` for authorized records. Use
   `thread_list(source, since, purpose, limit)` with the known source for
   the named agent, a recent time window and a small limit. Omit `source`
   when no agent was named. Use `project` or `place` only when the person
   asks for a specific project or folder. Filter by
   registered source and available attribution. Use the actual host if the
   person named a product, even if it shares an engine with another agent.
   Never guess a source ID or attribute an unrelated thread to that agent.
   When a project or directory filter returns no match, retry with the same
   source and recent time window without `project` or `place`. Some chat
   transcripts lack workspace metadata, and the other agent's working
   directory may differ from yours. Match any result to the requested
   workspace using its metadata or enough authorized thread evidence.
2. Use the timestamp and title from the matching thread. If that evidence
   is insufficient and records are permitted, read only enough of that
   thread to establish the latest observed task or outcome.
3. Report the agent, source and time of the latest observation. Say when
   the result is historical, stale, missing or from a source that does not
   capture this client. If workspace attribution remains unclear, say so.
   A saved task lookup and a collected chat lookup use separate tools.
   Describe a task as currently running only when
   a live status source the person authorized confirms it. If that source
   is unavailable, report the latest observed activity and say live status
   is unverified for the named host or source. Do not inspect screens,
   unrelated apps or unrelated chat history.
