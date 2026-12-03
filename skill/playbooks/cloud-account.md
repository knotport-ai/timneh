# Scan new chats in the approved Codex Cloud account

Use this route only for an explicit account-wide request. Record the owner's
authorization time in Unix seconds once. Use a dedicated collector, a private
destination profile and a separate state directory for each approved setup.
Keep the cutoff, account references, destination and source fixed.

1. On the signed-in desktop, create an owner-only directory with mode 0700
   outside any repository or shared folder. Use its canonical absolute path.
   Verify the installed Timneh CLI supports account enrollment and the
   `codex-cloud-chat` import format. Select the approved node explicitly,
   using its verified gateway as `GATEWAY`. Save the enrollment inside
   the private directory as `enrollment.json`.

   ```sh
   timneh environment enroll-account-session-export --node GATEWAY --name COLLECTOR --profile PROFILE --key-file FILE --json
   ```

   Use the returned collector ID, node address and source ID in the next
   step. If the enrollment file already exists, verify the enrollment and
   reuse it. Do not enroll another collector for the same reader.

2. Have the owner select two private, unshared Codex Cloud chats on the
   intended signed-in desktop. Read their metadata with `hostId: "durable"`,
   `includeTurns: false` and `includeOutputs: false`. Record the exact IDs and
   creation times only. These chats stay out of imports and provide evidence
   of continuity of visibility. The reader verifies visibility and matching
   metadata. Check sharing manually in Codex. Stop and reverify if the
   account or workspace changes, or if either reference is shared or disappears.

   Use this shape to write an owner-only input file with mode 0600. Resolve
   the installed CLI to a canonical absolute executable path. Use the
   canonical profile name returned by the node and a fixed nonsecret account
   label that uses only letters, digits, underscores or dashes.

   ```json
   {
     "timnehPath": "ABSOLUTE_TIMNEH_EXECUTABLE",
     "gateway": "APPROVED_GATEWAY_WITHOUT_TRAILING_SLASH",
     "nodeAddress": "NODE_ADDRESS_FROM_ENROLLMENT_RESULT",
     "collectorId": "COLLECTOR_ID_FROM_ENROLLMENT_RESULT",
     "exportSourceId": "SOURCE_ID_FROM_ENROLLMENT_RESULT",
     "profile": "APPROVED_PROFILE",
     "accountBinding": "local-account-reader",
     "privateReferences": [
       {"id": "FIRST_CHAT_ID", "createdAt": 1700000000},
       {"id": "SECOND_CHAT_ID", "createdAt": 1700000001}
     ],
     "notBefore": 1700000010
   }
   ```

   Run the installed [setup helper](../scripts/codex-cloud-account-setup.py)
   using Python 3. It checks the saved enrollment and verifies the active
   source on the exact gateway, node and collector. It pins private copies
   of the helpers and accepts an identical setup on reruns.

   ```sh
   python3 -I SETUP_HELPER setup PRIVATE_DIRECTORY PRIVATE_INPUT
   ```

3. From a dedicated local Codex desktop chat, test one run. In a single
   programmatic tool call, set `root` to the absolute private directory.
   Use the version pinned at setup. Its loader checks the helper hashes
   and re-verifies the destination before any Cloud tool call. Keep the
   loader output inside the same programmatic call.

   ```js
   const root = "PRIVATE_DIRECTORY";
   const quote = (part) => "'" + String(part).replace(/'/g, "'\"'\"'") + "'";
   let loaded = await tools.exec_command({
     cmd: ["python3", "-I", root + "/codex-cloud-account-setup.py", "load", root]
       .map(quote).join(" "),
     login: false, yield_time_ms: 10000, max_output_tokens: 16000,
   });
   let output = loaded.output;
   for (let i = 0; loaded.session_id !== undefined && i < 3; i++) {
     loaded = await tools.write_stdin({
       session_id: loaded.session_id, chars: "", yield_time_ms: 3000,
       max_output_tokens: 16000,
     });
     output += loaded.output;
   }
   if (loaded.exit_code !== 0) throw new Error("Account reader could not load.");
   const { scripts, options, privateReferences } = JSON.parse(output);
   const { createCodexCloudAccountGuard, scanCodexCloudAccount } = new Function(
     scripts.join("\n") + "\nreturn { createCodexCloudAccountGuard, scanCodexCloudAccount };",
   )();
   const verifyAccount = createCodexCloudAccountGuard(options.accountBinding, privateReferences);
   const result = await scanCodexCloudAccount(tools, { ...options, verifyAccount });
   if (result.status !== "scanned" || result.retry > 0 || result.discoveryRetry > 0) {
     throw new Error(JSON.stringify(result));
   }
   text(result);
   ```

4. If the owner also wants recurring collection, use the desktop's official
   automation tool to attach a local heartbeat to that same dedicated chat
   every five minutes. Pass the dedicated chat ID as the heartbeat target,
   choose local execution and use the automation tool's supported schedule
   field. Check existing automations for that chat and reader first. Reuse and update the existing automation by ID if one matches.
   Resolve multiple matches with the owner before proceeding. If none
   matches, create one and record its ID in the private reader directory.
   Use the reader invocation above and only its local directory as the
   recurring prompt. Keep enrollment contents, account references, node
   values and transcript text out of the prompt. Report only status and
   counts. Let a stopped run or a run with retries fail so the automation
   can notify the owner when configured for failures only. Verify one scheduled run
   can load the same files and tools in that chat, and verify records access
   on the specified node. Pause the heartbeat to stop reads or revoke the
   dedicated collector to disable its enrollment.

Each run checks active and archived durable Codex history. It takes the
newest pages and advances one older page per lane when available. Before
reading a transcript it checks creation time. Only chats created after the
authorization second qualify. Updates in already imported chats can trigger
another sync. A private queue checkpoints confirmed imports and reports
counts without listing chat IDs or titles. **imported** counts confirmed
append-only transfers, including replays. **edited** flags a change to a
previously observed title or message, including when new messages were
also appended. Archived titles and same-key records retain their original values. **bounded** counts read or transfer limits and is included in retries.
**discoveryRetry** counts history lanes whose continuation was kept for
a later run after a transient or unrecognized failure.
