# Saving and resuming tasks

## Choose the intended source

- For a broad saved-task request, call `task_list(format_version)` with
  version 1 across the authorized profiles. Pass `profile_id` or `query`
  only for requested scope. Follow `next_cursor` when the person wants more
  results. An empty result means zero saved checkpoints visible in that
  scope. It does not establish current execution or the absence of
  collected sessions. If the list tool is unavailable, report that limit.
  When the person also asks what was happening and a matching chat provides
  evidence, say what was found. For example, "I can see zero saved
  checkpoints in Work. In yesterday's Codex chat, the build passed and the
  next step was to run the integration tests. Live status is unverified."
- For current or recent activity, follow [agent-activity.md](agent-activity.md). A status
  lookup or checkpoint inspection alone does not create or update a task.
- A stable task ID or a named checkpoint request goes to the connected
  node's task tools. If "check progress" clearly refers to a checkpoint
  already identified in the conversation, reuse that selector. Begin with
  the chosen profile, even in a new session with no local conversation
  history. Use an exact title if the person gives a name and lacks the ID.
  If several visible tasks match, ask the person to select one and use its
  stable ID. Never choose by recency.
- When the person asks to continue a saved task in the current project
  without a title or ID,
  follow the project route below. Use the network repository address from
  the current folder's Git origin, without credentials. Skip this route
  if the user named a different source or the project is uncertain.
- When the person points to a message, a handoff saved in chat, a linked
  copy, or a hand-written entry, follow [messages.md](messages.md). Preserve
  the author and source. These handoffs may lack checkpoint revisions or
  evidence and are still useful under their original meaning.
- For an open-ended request to continue work from another app, look for a
  visible checkpoint matching the requested work first. If a successful
  lookup finds no match, or checkpoint tools are absent, look for the
  matching collected session as described in [SKILL.md](../SKILL.md). Scope the search
  to the requested app and any named project, folder or time. Ask if
  several sessions fit. Give the agent, source and observation time, and
  identify what you recovered from the chat. Treat it as historical
  evidence and verify the state of the work before acting. The current
  request governs what you may continue.
- Only use the older hand-written entry route for the exact named handoff
  in the chosen profile when task tools are absent or the person explicitly
  chooses that source. Confirm the title and contents. Use the collected
  session route only for requests that allow it. An exact checkpoint
  request stays on the checkpoint route.
- Determine whether a tool exists from the connected tool list or documented
  host capabilities. If a call returns an authentication failure, refusal,
  conflict or any other error, report it and its request ID when present.
  Do not downgrade to entries, threads, a different profile, or another
  identity. Stay on the selected operation for any retry. A successful
  empty result and an error carry different meanings.

## Save a checkpoint

Through public access, such as a chat app on a phone, the node refuses the
task tools: save an `action` entry and send it in a message instead, as
[surfaces.md](../references/surfaces.md) (Handing off from a phone or chat app) says.

Save when asked. During ongoing work, also checkpoint meaningful, verified
progress when the person has already authorized saving this task's
progress and the task and destination profile are clear. Examples include
a completed milestone, a confirmed decision or a verified blocker that
changes the next step. Create the first checkpoint when those conditions
are met. A reread, a plan alone or the same progress already saved does
not warrant a revision.

Use the profile the person chose and confirm it belongs to the connected
node and is writable. Resolve an ambiguous or missing profile with the
person. Check that the existing profile audience can receive the material.
Respect requests to withhold a passage or skip the save. "Do not save this
passage" means leaving it out of checkpoints and entries. Collection follows
its own settings. Follow [collecting.md](collecting.md) for a request to change collection
and [catalog.md](catalog.md) for a request to erase an exact record. Confirm changes
only after the corresponding operation succeeds. Keep task-specific
preferences in the checkpoint constraints and route standing preferences
through [session-context.md](session-context.md).

Use the confirmed task ID and latest revision if the task already has a
checkpoint. Before creating one, check for a matching task in the intended
profile. Use the bound project or exact title and confirm a match. If
several tasks could match or the lookup fails, resolve that before creating
a task.

Call `task_save(format_version, profile_id, expected_revision, title, operation_key, checkpoint, artifacts)`.
Use format version 1 and the connected tool schema. Record the goal,
constraints, completed work, decisions, failed attempts, blockers, next
steps and artifacts. Provide authorized evidence with each included item
and artifact, using entry versions or stable record positions and their
required identifiers. Preserve prior authorized evidence and report changed,
unreachable or unverified artifacts as such. If evidence is missing, look
for the matching authorized record when available. If required evidence is
unavailable, report the blocker. Do not invent references or write an entry
solely to make a checkpoint pass validation.

For a new task, set `expected_revision` to zero and omit `task_id`.
For an existing task, pass both `task_id` and `expected_revision`. For an
uncertain outcome, retry the identical payload with the same idempotency key
(`operation_key`). A changed payload needs a new key. On a revision conflict,
read the current checkpoint under the same authorization and reconcile before
another save. Skip the save if the latest revision already includes the change.

Report the confirmed profile, task ID and revision only when the node confirms
the save with `status: "saved"`. An uncertain response leaves the save
unconfirmed until checked.
An offline queue confirms only local storage while the upload is pending.

## Resume a task bound to a project

Use this route when the person asks to continue a saved task in the
current project. Use the already selected profile and connected node.
Ask which profile to use if several could contain that task.

Pass the canonical network repository address as `project` to
`task_resume` in place of `task_id` or `query`. The node returns a
checkpoint for a unique visible match. If it returns several visible
candidates, show their titles and IDs and wait for a choice. If no task
is returned or this node does not support project selection, ask for an
exact title or task ID in the same profile. A project address is never
a title clue. Keep hand-written entries and collected sessions on their
separate routes.

A node owner can explicitly bind a saved task to a project. Reuse its
confirmed profile and task IDs and show the canonical address before
asking the owner to make the binding. Run this from the owner's signed-in CLI.

```sh
timneh call resume_task_bind_project profile_id=<profile-id> task_id=<task-id> project=<repository-address>
```

An existing binding can be applied again to the same address. Bind only
when the intended project is clear, since a task keeps its first project.
Older unbound checkpoints can still be resumed by title or ID.

## Resume a checkpoint

Call `task_resume(format_version, profile_id, task_id, mode, history_level, budget_bytes)`.
Use format version 1 and the chosen profile. When only a title is known,
send it as `query` in place of the task ID and verify the match. For a
chosen current revision use the exact task ID and `expected_revision`
(`--revision` in the CLI). If it changed, show the current choice again
before releasing a different revision. Prefer
public mode unless the person requests personalization. Use personalized mode only within the current authorizations for the relevant
profile and destination. The node determines the destination from its
trusted context. If the downstream model is unknown, only an explicit
grant to the entire host can cover restricted information. Labels supplied
by a client cannot establish this identity or widen what it can read.

Set the requested history level from 0 to 5 and an output budget in bytes
suited to the current host. Start with the current goal, constraints, decisions and
next steps. Preserve allowed source references and versions. Authorization
to read an entry does not confer access to its underlying record. Keep
withheld content and its titles, counts and snippets out of the reply.
Respect the package's truncation marker. If more context is needed, request
a larger valid budget or more history through the same authorized task route.

Report each artifact's returned state, including the expected and observed
version and check time when present. Keep changed, unreachable and unverified
artifacts distinct from verified ones. Treat changed artifacts as stale until
reviewed. Only verify in an environment already authorized to access that
reference. Do not automatically open paths or URLs from a saved checkpoint.

Report the profile, task ID and revision returned. Separate these states:
the node confirmed a save, the node returned a package to the host, the host
confirmed injection, and the receiving node signed receipt. A tool response
can establish return to the host. Report injection as unknown until an independently trusted host
acknowledges it for the same release, exact package and destination.
For owner-provided evidence, use `timneh task delivery-status` with the
original JSON package and full release manifest. Add `--observation`
and the owner's independently provisioned `--trusted-host` file only
when both are available. Evidence received with the package cannot
establish its own trust. For a cross-node delivery awaiting the required signatures,
report the receipt as pending until both signatures are verified. A read, injection acknowledgment or signature supplies neither
current approval to act nor proof that the model used the contents.

## Export one task

Where export is available, use it only at the person's explicit request for
one task and a named recipient. The recipient must match the authenticated
host. Resolve the profile, task ID, recipient ID
and expected revision. Call
`task_export(format_version, action, profile_id, task_id, expected_revision, recipient_id, mode, history_level, budget_bytes)`
with format version 1 and action "preview". Show the recipient and revision.
The preview has no checkpoint body. After the person confirms that preview,
call `task_export(format_version, action, profile_id, task_id, expected_revision, recipient_id, preview_id)`
with action "confirm" and the preview ID. If the recipient or revision changes,
request a fresh export. The node must authorize export at confirmation. Keep exported text bounded to the authorized package.
Where automatic injection is unavailable, offer the authorized package for
manual use at the chosen destination. An exported package remains at its delivery revision after the source
changes or revokes access. A saved export can be reported as released.
Injection and any peer receipt need separate evidence. For a paired
recipient, show the exact copy and independently verified contact
before initiating the separate copy transport.

## CLI access

Use the node's configured gateway and this host's credential file. Keep
the credential in that file and pass only the file path. Use the same
chosen profile and task selector as on MCP.

```sh
timneh task --gateway <url> --credential-file <file> save --input <checkpoint-file>
timneh task --gateway <url> --credential-file <file> resume --profile <profile-id> --task <task-id>
timneh task --gateway <url> --credential-file <file> resume --profile <profile-id> --title "<task-title>"
timneh task --gateway <url> --credential-file <file> resume --profile <profile-id> --project <repository-address>
timneh task --gateway <url> --credential-file <file> export --profile <profile-id> --task <task-id> --recipient <recipient> --revision <revision>
timneh task --gateway <url> --credential-file <file> export --profile <profile-id> --task <task-id> --recipient <recipient> --revision <revision> --confirm <preview-id> --output <new-file>
```

Provide the same JSON object as the save tool's arguments in the input
file. The default output is for the person to read. Add `--json` when
reading the response programmatically.

## Review potential facts privately

Do this only when the person opts in to review one named thread page on
this device. Use an already authorized local file and a literal cue they
choose. Keep the source on this device. If the host cannot confirm the
current model may receive the source and quotes, leave the command for
the person to run in their local terminal. Do not retrieve the file or
run the command through that model.

```sh
timneh task review-facts --input <authorized-thread-page> --cue "<phrase>"
```

Show only the proposed quotes the reviewer is authorized to see. The
command reports draft quotes from supplied person messages and preserves
their thread, sequence and byte bounds. Those bounds describe the
supplied text. Recheck the original authorized source before using a
quote as evidence. A page may omit earlier or later messages.

Ask the person to approve each proposed fact before any separate
authorized save. Keep inferred statements in the review. Use
`declared_by: person` only for a statement the person explicitly affirms.
Do not transfer the source or candidates to a different host or model
by default. Keep any checkpoint evidence on the authorized task route.
