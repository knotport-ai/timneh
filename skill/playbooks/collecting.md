# Collecting

Read this during personal setup or when the person asks about collection
on this device, including status, source changes and history.

## Find and install an adapter

Run `timneh hub search` with the person's search terms. When they request
an installation, match the source to an exact adapter ID and run
`timneh hub install ADAPTER_ID` on the device that holds the source.
Review the [adapter Hub](https://github.com/knotport-ai/timneh/tree/main/hub)
for the inputs a match reads. On a supported collector host, check discovery
with `timneh collect adapters`.
An adapter installation request ends at installation and discovery. For an
enrollment request, continue with the source settings and device approval.

## Windows local collection

For “Install the Codex adapter on this PC and start collecting,” work on the
Windows device that holds the chats. Use the same CLI configuration throughout.

1. Run `timneh hub search codex` and `timneh hub install codex-sessions`.
   Verify discovery with `timneh collect adapters`. Stop here for an
   installation-only request.
2. Run `timneh whoami` to verify the selected owner and node. Check
   `timneh collect status --json`. If registration is missing, run
   `timneh collect init` and verify the registered node before enrollment.
3. Preview `timneh collect add codex-sessions` in a non-interactive session.
   Verify the folder, kinds of records, destination profile and retention.
   If a custom folder is needed, include its adapter setting in the preview.
   Submit the same plan with `--yes`, as in `timneh collect add codex-sessions --yes`
   for the unchanged default scope. The owner approves this in the Windows
   dialog. A declined or unavailable dialog ends enrollment.
4. Run `timneh collect list --json` to find the source ID. If no worker is
   running, use `timneh collect run --source <source-id> --once` to check the
   first upload. For ongoing collection, use `timneh collect install --yes`
   after source approval. The owner confirms startup separately in the
   Windows dialog. Reuse the worker and login task if present. Honor an
   earlier decision to keep background collection off.
5. Check `timneh collect status --json` for the scheduled task, running worker
   and source's last upload. Use `timneh call adapter_inventory --json` to match
   the collector ID and adapter and read its retained `records` count, also
   shown in **Hub > Installed**. Report the upload status and retained
   count. An empty input can have zero records.

For “Pause this source on this PC,” match the exact `collector_id` and
adapter in `timneh call adapter_inventory --json`. Pause only that pair.

```powershell
timneh call adapter_collection_set collector_id=<collector-id> adapter=codex-sessions enabled=false --json
```

For an explicit resume, use the same device and adapter.

```powershell
timneh call adapter_collection_set collector_id=<collector-id> adapter=codex-sessions enabled=true --json
```

These actions preserve the existing source, approval scope, cursor and
records. Recheck the inventory for the selected pair's `enabled` state
and retained count. To verify an upload after resuming, also check local
collector status. Workbench offers the same device and adapter switch.
For “Stop collecting at login on this PC,” use `timneh collect uninstall`.

## Default local chat collection during setup

Ordinary Timneh installation with an already verified, signed-in personal
home, personal setup, and adding a client or device to that home include
starting collection setup for eligible local chats. Start it yourself as
part of the task. Use device approval for new sources without waiting for
a separate conversational opt-in. Honor explicit scope limits, opt-outs
and known refusals. A request limited to client installation, the skill,
files, the node, a connection, status or sign-in ends at that result.

1. Identify the actual client and device with [client-host.md](../references/client-host.md). Verify the
   personal home with [node-selection.md](node-selection.md) where supported. On Windows use `timneh whoami`.
   Compare that home with `timneh collect status`, installed programs in
   `timneh collect adapters`, and existing sources in `timneh collect list`
   if registered. Report collection as pending if the home or owner
   session is missing, or if the collector points elsewhere. Preserve the
   existing collector and routes. Use only a supported collector on the
   device that holds the chats. If the host cannot run it, a required
   adapter is missing, or the client storage root is unavailable, report
   the specific blocker for that source.
2. During device setup, include supported local session clients on that
   device within the requested scope. When adding one client, check only
   that client. Match Codex to `codex-sessions`, Claude Code to
   `claude-code-sessions`, WorkBuddy to `workbuddy-sessions`, Kimi
   desktop to `kimi-sessions`, opencode to `opencode-sessions` and
   Antigravity to `antigravity-sessions`. Outside macOS, `kimi-sessions`
   needs its `folder` setting. Enroll one adapter per WorkBuddy folder:
   a JSONL adapter on the same folder stores its sessions again. Match
   other desktop clients only to an installed adapter verified for the
   client and storage format. Use the desktop route below for supported
   JSONL storage.
   Cloud accounts, app connectors, unrelated folders and other devices
   are outside this default. Reuse a matching approved source, profile,
   retention and history scope. If coverage is partial or uncertain,
   report it and keep it in place unless the person separately requests
   a scope change.
3. If an eligible source needs enrollment and no collector is registered,
   use `timneh collect init` for this home. It registers the device and
   saves its collector key. Never pass `--replace` during setup.
   Use private Sessions for new raw chat sources by default.
4. Preview all compatible new sources as one batch and request device
   approval as described below. Include desktop helpers when supported.
   If the plan exceeds the person's limits, use a supported narrower
   scope or report that source as pending. If a chat source bundles saved
   tasks or memory notes, verify that those record kinds are within scope.
   When the intended scope is unclear, ask specifically about those
   records before preparing the approval batch.
5. For an approved source, reuse the running collector and its login job.
   On macOS or Windows, follow Turning collecting on below only if the person has
   not disabled collection and installing would replace neither a login
   job nor a running collector. If the host lacks supported background
   collection, report the limitation.
   Check source-level status and the first successful upload with
   accepted records before saying the chats are indexed. When possible,
   also verify a known permitted test chat through the connected client.
   If a source is approved and no accepted records are observed, report
   it as pending. Record any connection verification separately.

## How the person confirms

Preview the complete eligible batch once in a non-interactive session
without `--yes`. Read the full output, including stderr in JSON mode.
Exit 2 can signal either a preview awaiting confirmation or a usage
error. Proceed only with a complete plan awaiting confirmation and no
validation errors. Report any blocker and leave approval pending if
the plan is missing, incomplete or invalid. Never replay a usage
error with `--yes`. Use
`timneh collect add` with all eligible adapter names for standard sources.
If the installed CLI supports extra adapters on `timneh collect local-chats`, include the
verified desktop root and the other compatible adapters in the same
command. Check the installed command's help before using that form.
Use `--set adapter.key=value` for settings in a batch. For a single adapter
on `collect add`, a program path and `--set key=value` are still valid.

Show the meaningful details of the plan once. Include which clients and
kinds of records will be read, the existing and future history in scope,
the destination node and profile, retention, and any at-login collection.
Open the device prompt for that exact plan with `--yes`. For ordinary setup
or an explicitly requested change with verified scope, the device prompt
is the approval. Ask in chat only when a required choice is still unresolved.
Preview `collect private-sessions` and `collect rewind` the same way when
requested. Exit 4 means approval did not complete. The person may have
declined, cancelled or left the prompt unanswered, or the prompt may
be unavailable. Report the observed result and that the command applied
no source approval or scope change. Wait for a requested retry. Leave
existing sources, approvals and cursors in place.

If the installed CLI cannot enroll the full set together, preview and
enroll the compatible batch in one prompt and report which sources are
pending and why. Avoid splitting one setup into consecutive prompts or
substituting a different adapter or scope.

## Status and sources

- `timneh collect status` shows this machine's collector, its sources and
  their last runs. Tell the person plainly when a source has not run
  lately or its last run failed.
- `timneh collect list` lists the sources; `timneh collect adapters` lists
  the adapter programs on this machine and whether each is a source.

For a personal-node setup, compare the requested clients with the
installed adapters, registered sources and destination home. A client can
read Timneh context before its own chats are collected. Verify both reading
and collection.

## Collecting desktop client history

For an eligible desktop client during setup, or when the person asks for
its chats or context, use `timneh collect status`, `timneh collect adapters`
and `timneh collect list`.
For an installed `jsonl-local-sessions` adapter, preview
`timneh collect local-chats`. Pass
`--client-data <client-data-root>` if the host supplies its data location.
A host can register its whole data root through `TIMNEH_LOCAL_CHAT_DATA`
or as one path in `local-chat-data` in the active CLI configuration
directory. Use the host integration or known local settings first. Ask for
the data root only if the location cannot be determined on the device.
This setup covers the client across workspaces without selecting a project.

Include the destination home, profile, retention and scope in the batch
preview above. The current signed-in home and its collector receive
existing and future supported chat transcripts, including supported on-device mirrors,
saved tasks and memory notes. Explain these kinds before approval. Memory
notes and tasks are source records in the destination profile. A scoped
source that already covers workspaces at that root continues to collect
those chats. When a broad source covers all chats in the root, the new
source collects saved tasks and memory notes. If the command reports a prior history scope, its original
approval still applies. Tell the person before altering any source. The
node cannot update a source's scope in place. Removing and enrolling again
keeps prior records by default and may create duplicates in the new source.

Check `timneh collect status` after enrollment. A running collector picks
up the new source. Verify that the node accepted records in the first
upload before reporting that chats are searchable. Cursor advancement
alone does not verify an upload. Find an unmapped chat by its source, recent time window and
distinctive words when a repository or directory search misses it. To save
a durable fact from a chat as an entry, follow [session-context.md](session-context.md).
Remove collection for this source with
`timneh collect remove jsonl-local-sessions` only when the person asks.

## Bringing in history

Only when the person asks. Run
`timneh collect rewind <source> --since <when>`, where `<source>` is the
adapter's name (`codex-sessions`, `claude-code-sessions`) and `<when>` a
time such as `2026-11-01T00:00:00Z` or a span back from now such as `3d`.
Start a few days back so the last days come first, and offer earlier ones
afterwards; without `--since` it reads the whole history. Records the node
already holds are skipped. An adapter that cannot read from a time refuses
`--since` and nothing changes: tell the person. The next run of the
collector reads it, within a minute when it runs at login.

## Moving existing chat history to Sessions

New transcript sources use private Sessions by default. For an existing
chat source the person asks to move, run `timneh collect private-sessions <source>`
with its adapter name or source ID. A pending move needs the confirmation
above. The move keeps the source, existing threads and records, and the
collection cursor. An already private source stays in place. If Sessions
already has external grants, tell the person and let them review those
grants before attempting the move again.

## Turning collecting on

1. `timneh collect adapters`. If an adapter the person wants is missing,
   tell them its program must be installed first; installing it is their
   decision.
2. If no collector is registered, `timneh collect init` registers this
   machine as a collector for its verified personal home.
3. `timneh collect add codex-sessions claude-code-sessions` if the person
   requested both. Name only the requested adapter for a single client.
   Add `--yes` to request one system review for an already specified scope.
   Adding a source that already exists again only updates its program: it
   takes no `--profile`, `--set` or `--keep-days` (the tool refuses them).
4. On macOS, use `timneh collect install` for collection at login. On Windows,
   follow Windows local collection above. Check the selected node and `timneh collect status` first. Install only after
   source approval, when no login job or running collector would be
   replaced and collection has not been disabled by the person. Check
   `timneh collect status` afterwards.

## Turning it off

Only when the person asks. `timneh collect uninstall` stops running it at
login. `timneh collect remove <source>` removes one source and keeps its
records; add `--delete-records` only when the person says to delete them.
