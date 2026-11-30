# Context notes

This Node.js example connects to an owner session, writes a synthetic entry,
and reads it back. It can also enroll the journal adapter for a selected file
through the CLI's native approval. The [journal walkthrough](../journal-adapter/)
shows how a separate MCP client reads collected records.

From this directory, link the local SDK source.

```sh
npm install --no-save --no-package-lock ../../packages/sdk-js
```

In a terminal, sign in as the owner with `timneh login`. Set `NODE_ADDRESS`
to the full saved node address. If the signed-in account has no personal
node yet, set `ACCOUNT_SELECTOR` to its saved account selector and
`NODE_ADDRESS` to the intended address, using a host served by its gateway.

```sh
node notes.mjs create "$NODE_ADDRESS" "$ACCOUNT_SELECTOR"
```

To write and read a synthetic entry, first choose a profile, type, and
category from the node's definitions. Replace the uppercase shell
variables with your choices.

```sh
timneh --node "$NODE_ADDRESS" call definitions_list
node notes.mjs write "$NODE_ADDRESS" "$PROFILE" "$TYPE" "$CATEGORY"
node notes.mjs read "$NODE_ADDRESS" "$PROFILE"
```

To try file collection, build the [journal adapter](../journal-adapter/)
from the repository root with `cargo build -p example-journal`. Add that
build's binary directory to `PATH` before running the example. Register the
collector once if the selected CLI configuration has no collector.

```sh
node notes.mjs adapters "$NODE_ADDRESS"
node notes.mjs init "$NODE_ADDRESS" Notes
node notes.mjs enroll "$NODE_ADDRESS" "$PROFILE" ./journal.txt
```

The enrollment command targets the example fixture and asks for native
approval. To upload its records, enter the returned source ID as
`SOURCE_ID`, then use the same CLI configuration:

```sh
timneh --node "$NODE_ADDRESS" collect run --once --source "$SOURCE_ID"
node notes.mjs adapters "$NODE_ADDRESS"
```

The entries returned by `read` are the notes written by the SDK. The journal
adapter uploads records, which have their own lifecycle.
