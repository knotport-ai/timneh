# Collect and read a journal

This walkthrough collects a synthetic journal into a test node with the CLI
and reads the records back from a second MCP client. It runs on macOS or
Linux, in a POSIX shell, from the repository root. Use a test node you can
discard and an existing test profile on it. With a second paired test node,
you can also [send one selected update](#optional-send-one-selected-update).

## Use a separate CLI configuration

The walkthrough keeps its own CLI configuration, so it cannot change the
sessions or the collector of your usual one. A configuration has one
collector at a time.

```sh
cargo build --locked --target-dir target -p example-journal
work=$(mktemp -d)
echo "$work"
export TIMNEH_CONFIG_DIR="$work/cli"
timneh login
timneh whoami
timneh profiles
```

Sign in to the test node as the owner and check that `timneh whoami` shows
it. Set `PROFILE` to a test profile from the list, for example
`PROFILE=Work`.

If you open a new terminal, go to the repository root and set the same
values again before any other command. Replace `WORK_FOLDER` with the
folder printed by `echo`, then check that `timneh whoami` shows the test
node.

```sh
work=WORK_FOLDER
export TIMNEH_CONFIG_DIR="$work/cli"
PROFILE=Work
timneh whoami
```

## Enroll one file

```sh
head -n 1 examples/journal-adapter/journal.txt > "$work/journal.txt"
timneh collect status
timneh collect init --name 'Journal example'
timneh collect add "$PWD/target/debug/timneh-adapter-example-journal" \
  --set file="$work/journal.txt" --profile "$PROFILE"
timneh collect list
```

Skip `collect init` if `timneh collect status` already shows a collector
for the test node, for example when you repeat the walkthrough with the
same folder. Do not add `--replace` to `collect init`. In a terminal where
`TIMNEH_CONFIG_DIR` is not set, it would remove your usual collector from
its node.

Review the journal path and destination profile in the approval prompt
before you confirm. The collector keeps the adapter's path and a hash of
the program. If you rebuild the adapter, run the same `collect add` command
again. The commands below name the source by its adapter, `example-journal`.

## Give the second client access to records

The second client reads records with `thread_list` and `thread_read`. These
tools need read access at `records` depth to the destination profile.

- A client connected with `timneh connect codex` or `timneh connect claude`
  acts with the owner's access and already reads records. The command
  replaces that client's existing `timneh` server entry, so for a test node
  set `CODEX_HOME` or `CLAUDE_CONFIG_DIR` to a separate folder first.
- A client added by the node's MCP address and approved in Workbench, as
  described in [Surfaces](../../skill/references/surfaces.md), gets read
  access at `entries` depth, which excludes threads. Workbench cannot change
  the depth. As the owner, find the agent's ID and grant `records` depth.

  ```sh
  timneh agents
  grants=$(printf '[{"profile":"%s","read":true,"depth":"records"}]' "$PROFILE")
  timneh call agent_set_grants id=AGENT_ID grants="$grants"
  ```

  Replace `AGENT_ID` with the ID from the list. This call replaces all of
  that agent's grants, so list every profile it should keep;
  `timneh --json agents` shows its current grants. Changing the agent's
  access in Workbench later sets its grants back to `entries` depth.

In the second client, `context_schema` shows `"depth": "records"` on the
profile once it can read records.

## Read the journal from the second client

1. Run the collector once.

   ```sh
   timneh collect run --once --source example-journal
   ```

2. In the second client, call `thread_list` with
   `{"source":"example-journal"}`. Find the `Journal` thread in `threads`.
   Use its `id` in `thread_read` with `{"id":"THREAD_ID","kinds":["message"]}`,
   replacing `THREAD_ID` with the returned ID. The response should show
   `thread.source` as `example-journal` and exactly one item, "Sowed two
   rows of peas by the north fence." If more than one thread matches, use a
   fresh test node, or a fresh test profile with the reader's grant
   restricted to it.

3. Append the second update and collect again.

   ```sh
   sed -n '2p' examples/journal-adapter/journal.txt >> "$work/journal.txt"
   timneh collect run --once --source example-journal
   ```

4. Repeat `thread_read` on the same thread. Expect the first item followed
   by "Watering shifts now start at eight on Saturday."

5. Append the private synthetic note and collect again. The reader should
   now see all three records in the same thread. Call `thread_list` with
   `{"source":"example-journal"}` again: it should still return exactly one
   thread.

   ```sh
   sed -n '3p' examples/journal-adapter/journal.txt >> "$work/journal.txt"
   timneh collect run --once --source example-journal
   ```

6. Collect again without changing the file. The same thread should still
   return three records in order.

   ```sh
   timneh collect run --once --source example-journal
   ```

7. To test re-ingestion, rewind the source, confirm in the terminal, and
   collect once more. Repeat `thread_read`. The `thread.records` count
   should stay at three when the same file is read from the start again.

   ```sh
   timneh collect rewind example-journal
   timneh collect run --once --source example-journal
   ```

If your MCP client can save the `thread_read` result as JSON, run
`node examples/journal-adapter/verify-read.mjs first < thread-read.json`
against the first read. Use `second` after the second update, `private` after
the private note, `repeat` after the unchanged run, and `rewind` after
re-ingestion. The verifier accepts the result object or the full MCP tool
result. It checks the adapter name, journal title, complete record count,
and exact message contents and order, and exits with a nonzero status if
any of them differ.

## Optional: send one selected update

Use two compatible test nodes with completed [pairing](../../skill/playbooks/pair.md)
and a route configured for message delivery. Each owner uses their own
signed-in CLI. Use the verified fingerprints from pairing as
`SENDER_ROOT` and `RECIPIENT_ROOT`. Run the sender's commands in the
walkthrough's configuration, where `timneh whoami` shows the sender's test
node.

Save the `thread_read` result after all three records have arrived as
`thread-read.json`. Set `THREAD_ID` to the verified thread ID from the
walkthrough. The verifier checks the thread and extracts just the first
update. Run this on the sender to display the selected text:

```sh
body=$(node examples/journal-adapter/verify-read.mjs excerpt "$THREAD_ID" < thread-read.json) &&
  node -p 'JSON.parse(process.argv[1]).text' "$body"
```

After the extraction succeeds, confirm the displayed text and the
recipient. Choose a fresh UUID as `DELIVERY_ID` and send the selected body:

```sh
timneh --json call exchange_send \
  peer="$RECIPIENT_ROOT" kind=copy.message body="$body" act="$DELIVERY_ID"
timneh --json call exchange_outbox act="$DELIVERY_ID"
```

`queued` means delivery is pending. The `sent` state and receipt show that
the recipient node received the message. Use the same delivery ID, body and
destination to retry the same send.

On the recipient, replace `RECIPIENT_NODE` with the recipient's own node
address. Read the inbox and match the item by `id` and `sender`. Confirm
that `body.text` contains only the selected update.

```sh
timneh --node "$RECIPIENT_NODE" --json call exchange_inbox
```

If the recipient chooses to acknowledge the message, set `RECIPIENT_PROFILE`
to an existing profile and run:

```sh
timneh --node "$RECIPIENT_NODE" --json call exchange_accept \
  sender="$SENDER_ROOT" act="$DELIVERY_ID" profile="$RECIPIENT_PROFILE"
```

The transfer is a signed inbox message carrying just the selected text.
Acknowledging it marks the inbox item accepted. Profile access and copies
of entries are separate operations, and the two remaining journal records
stay on the sender's node.

## Stop collecting

Remove the enrolled source. Its records stay unless you add
`--delete-records`.

```sh
timneh collect remove example-journal
```

If the test node runs on this machine, run `timneh discovery off` before
you delete the folder: signing in to a local node starts discovery for this
configuration. Then delete the walkthrough folder, which holds the
synthetic journal and this configuration's session and collector key.

```sh
rm -r "$work"
```
