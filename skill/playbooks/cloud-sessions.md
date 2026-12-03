# Find an original cloud session

Use this route when the person asks what cloud environments or sessions
they can access, or asks to find, read or continue a cloud conversation.
Use the node selected by the connection and give a short purpose for
each read. Proceed with the best available identifier the person gave,
such as the environment, title, project or words from the conversation.

1. If the node exposes `session_environment_list(purpose)`, use it to
   discover visible environment names and kinds. Use `kind` to distinguish
   a `sandbox` from a `folder` or `host`. A `session_count` covers readable
   sessions in the default list for that environment. It gives no evidence
   of live compute or direct access to the provider.
2. If the catalog tool is unavailable, use `environment_list(purpose)`
   when exposed, and use a visible environment name as the filter. If
   neither is available, use the given environment name with the thread
   tools if they accept it. Otherwise try an authorized thread search by
   project, title or words and verify attribution from the result. Report
   which checks were available. Do not treat a missing tool or filter as
   evidence that an environment or session is absent.
3. Use `thread_list(environment, project, query, purpose)` to find the
   session. Supply `project` or title words in `query` only when known. For
   a phrase or decision in the conversation, use
   `thread_search(environment, query, purpose)`. Read the selected
   thread with `thread_read(id, kinds, purpose)` and `kinds` set to
   `["message"]`. Use `around` with the hit's `seq` to read its context.
   If several sessions fit, ask which. Report the source and visible
   environment from the selected thread. A saved checkpoint may help with
   continuation, but it does not establish what the original turns said.

Environment read access controls name discovery. A records-depth grant
on the session's profile controls original history. Report a grant
gap if the connection shows it. A visible environment with zero results
can mean the relevant records were never collected or are outside the
client's scope. Say what the node returned, and distinguish a known
grant gap from a known ingestion gap. Provider history becomes readable
after an owner-authorized source imports the original turns. A read
request does not authorize enrollment, export or collection changes.

## Sync selected Codex Cloud chats

Use this route for a direct request to collect specific chats into the
owner's Timneh node. Confirm the selected chats, destination environment
and profile with the owner if anything is ambiguous. Use a private profile
unless the owner names another destination. Use only chats the owner has
selected for collection. Exclude chats with credentials or private data
outside the approved scope.

1. In the owner's signed-in Codex desktop app, resolve known chat IDs on
   the `durable` host. For title-only selections, use
   `list_threads(mode: "history", source: "codex", hostId: "durable")`
   and its pagination to find the matching title. Inspect metadata only
   during selection. Ask the owner to choose if several chats match.
2. Use an owner-approved, unexpired session-export enrollment file
   on this machine. To create one after the owner authorizes enrollment,
   use `timneh environment return ENVIRONMENT --for session-export --key-file FILE --profile PROFILE`
   while signed in as the owner. Follow the owner approval flow. Keep
   the file private and outside the repository. The host running the
   importer must be able to reach the enrollment's collector gateway.
   A public MCP connection provides a separate read route.
3. From the desktop's programmatic tool runtime, invoke the bundled
   [sync helper](../scripts/sync-codex-cloud.js). It requires the Codex desktop
   `read_thread` tool plus local `exec_command`, `write_stdin`, Python 3
   and a Timneh CLI with the `codex-cloud-chat` import format. Run it on
   the machine holding the enrollment, with the same signed-in Codex
   account that owns the chats. Use the trusted installed skill's
   helper source only. Add this invocation after that source in the
   same programmatic tool call. Supply the owner-approved IDs and
   absolute local paths for the CLI and enrollment file.

   ```js
   const result = await syncCodexCloud(tools, {
     threadIds: selectedThreadIds,
     timnehPath: localTimnehExecutable,
     enrollmentPath: privateEnrollmentFile,
   });
   text(result);
   ```

   The helper reads approved chats in order and returns one status per
   chat in that order. A successful transfer reports
   `append-only import confirmed`. It accepts up to five IDs per run and
   follows the provider's older turn and item cursors. Each turn page
   contains up to ten turns. The helper
   assembles the complete history before import, up to 32 provider
   reads per chat, 48 reads and 90 seconds across the run, 3,200 items
   per chat, and a 512 KiB transfer frame. If a chat changes during paging,
   try again after it settles. The importer rejects truncated or
   incomplete messages. The CLI imports user text and
   final answers with their original IDs. Tool activity, commentary and
   attachments stay out of the imported record. Transcript content
   flows through the tool runtime to the CLI's stdin without creating
   a transcript file or putting content in process arguments or output.
   Use a tool host authorized to handle the selected transcript.
4. Verify the imported thread by its enrolled environment and source
   using the Timneh read route above. If the provider refuses a read,
   a response is partial, or the CLI import fails, report the status
   for that selection. Retry the same fixed IDs after the failure is
   resolved. Removing an ID from future runs stops subsequent reads.
   Use Timneh's own record controls for records already imported.

Run the helper again for an owner-requested sync. If the owner requests
a schedule, use a local Codex automation and keep its exact selection
fixed. First verify a manual run on the intended local host. Then
verify a scheduled run has the same signed-in account, tools, local
paths and gateway access before relying on the automation. Keep
enrollment contents out of the prompt. Stop on missing access or
enrollment expiry. Browser-only Codex, a generic cloud sandbox and a
standalone Timneh collector cannot invoke these desktop tools.

## Scan new chats in one approved sandbox

Use this route when the owner asks to collect new Codex Cloud chats
from one sandbox. Approve the exact Timneh node and sandbox, the
registration source, and the separate destination source and profile.
Keep this scope fixed across runs. Discard registrations that cannot
be attributed to this exact source. A request for one chat or a read
request does not authorize this standing scope.

1. With the owner signed in, authorize a dedicated sandbox registration
   collector via `timneh environment return ENVIRONMENT --for codex-cloud-registration --key-file FILE`.
   Use a separate `session-export` enrollment on that same environment
   for the desktop importer. Keep the export enrollment on the owner desktop.
   Choose the task's registration route:

   - For the node's private gateway, give the sandbox only the registration
     enrollment through its private configuration. Have each new task run
     `timneh environment register-codex-cloud-session --enrollment FILE`.
   - For public HTTPS, the owner enables the dedicated route with
     `timneh node public registration-on` on the node's machine. Copy the installed [registration script](../scripts/register-codex-cloud-session.py)
     into the sandbox during environment setup. Add
     `TIMNEH_CODEX_REGISTRATION_AUTH` as a Codex Cloud HTTP secret for the
     exact gateway host, using the registration enrollment's key. Set
     `TIMNEH_CODEX_REGISTRATION_URL` to the gateway's full HTTPS
     `/collect/v1/codex-cloud-registration` endpoint on port 443. In the
     environment's Start skill, ask each new task to run
     `python3 register-codex-cloud-session.py` from the script's installed
     location. Keep the enrollment file on the owner desktop.

   Both routes use the task's `CODEX_THREAD_ID`. A registration credential
   can submit well-formed IDs, so use it only in a trusted sandbox. Start
   instructions depend on the task running them. Verify a fresh task's
   registration before scheduling transcript scans.
2. Verify the owner CLI session can reach the designated node through its
   pinned gateway. Read the sandbox UUID and node address from
   `timneh environment show ENVIRONMENT --node GATEWAY --json`.
   Use the source UUIDs from the approved enrollments. Call
   `codex_cloud_registrations` once with those bindings to get the
   actual node UUID. The operation accepts a JSON object with `node`
   (the address), `environment`, `registration_source` and
   `export_source`. Pin the resulting node UUID with the other values.
   Keep the private state
   database in a directory owned by the scheduler user with mode 0700.
   Use a separate database for each approved setup. Verify the installed
   CLI supports the provider commands and the destination checks
   `--expected-gateway` and `--expected-source`. The node must expose the
   owner-only `codex_cloud_registrations` operation. An older node or CLI
   needs the corresponding release before scheduling can begin.
3. In the programmatic tool runtime, load the trusted installed
   [sync helper](../scripts/sync-codex-cloud.js), [scan helper](../scripts/scan-codex-cloud.js) and use the installed
   [checkpoint script](../scripts/codex-cloud-scan-state.py). Append the following invocation after
   both JavaScript sources in one tool call. Use the real approved
   values from local configuration. Keep enrollment contents and
   transcript text out of the automation prompt.

   ```js
   const result = await scanCodexCloud(tools, {
     timnehPath: installedTimnehExecutable,
     enrollmentPath: localExportEnrollment,
     gateway: selectedGateway,
     nodeAddress: approvedNodeAddress,
     nodeId: approvedNodeId,
     environmentId: approvedSandboxId,
     registrationSourceId: approvedRegistrationSourceId,
     exportSourceId: approvedExportSourceId,
     statePath: privateCheckpointDatabase,
     stateHelperPath: installedCheckpointScript,
   });
   text(result);
   ```

   The scan reads at most five canonical registrations per run. It
   verifies the source, sandbox and node before reading any chat. It
   checks Codex creation metadata and skips chats created before
   the first whole second after enrollment without retrieving their
   turns. This also excludes the enrollment second, when the provider
   timestamp cannot establish ordering. The importer checks the same
   destination gateway and export source.

   Later sweeps check metadata for previously imported chats and refresh
   changed chats. An idle chat with a verified unchanged timestamp can
   skip transcript retrieval. The provider timestamps have second-level
   precision, so an active or recent snapshot may be replayed when
   the chat is idle and its reported update is at least five seconds
   old. A failed refresh retries on a later sweep. The checkpoint
   advances after each page and wraps at the last page.

   Chat history limits are the same as for selected sync. When a chat
   exceeds a provider read or transfer limit, the scan
   reports a failed refresh and the existing imported history remains
   available. A missing source, expired enrollment, scope mismatch or
   unavailable tool stops the affected run.
4. Verify a synthetic registration and import on the intended signed-in
   Codex desktop. Verify readback from any downstream client, such as
   Kimi, only through a connection to this same node with records-depth
   access to the export profile. Use one local Codex automation only if
   the owner asks and after the local checks. Use a stable executable
   and installed skill paths, and verify the first scheduled run can
   reach the same desktop tools, Python, database and node under that
   scheduler user. A development build path can change after rebuilds.
   Cancel the schedule to stop reads. Revoke the dedicated collectors
   to disable their credentials.

For owner-approved account-wide collection, use [Cloud account](cloud-account.md).
