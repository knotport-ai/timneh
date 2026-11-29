# Build a Timneh adapter

A Timneh adapter reads a source and emits threads, records, and cursors as
newline-delimited JSON. A collector runs the adapter and handles delivery to
the node. The Rust kit handles command dispatch, input parsing, output
validation, and stop signals. See the [adapter protocol](../spec/adapters.md)
for command inputs, output fields, and limits.

## Build and check the journal example

From the root of your clone or fork, run these commands in a POSIX shell with
Rust 1.89 or later. The checker appends to the temporary journal to test live
collection.

```sh
cargo build --locked --target-dir target -p example-journal -p timneh-adapter-check

sample_dir=$(mktemp -d)
printf '%s\n' 'Opened the garden gate.' 'Watered the seedlings.' > "$sample_dir/journal.txt"
printf '%s\n' '{"file":"journal.txt"}' > "$sample_dir/config.json"

(
  workspace_dir=$PWD
  cd "$sample_dir"
  "$workspace_dir/target/debug/timneh-adapter-check" \
    "$workspace_dir/target/debug/timneh-adapter-example-journal" \
    --config-file config.json \
    --append-to journal.txt --append-line 'Synthetic journal entry {n}'
)

rm "$sample_dir/journal.txt" "$sample_dir/config.json"
rmdir "$sample_dir"
```

A successful run ends with a summary showing `0 failed`. The last two
commands remove the sample files.

The checker runs the adapter's `describe`, `check`, and `collect` calls.
It checks record shape, cursor resumption, pagination, and graceful shutdown.
With `--append-to` and `--append-line`, it also verifies delivery as new lines
arrive and confirms that a partial line waits for its terminating newline.

## Adapt the example to your source

1. Copy [the journal example](../examples/journal-adapter/) into a new
   directory and add that directory to `members` in the root
   [Cargo.toml](../Cargo.toml).
2. Give the Cargo package a unique name. Set `Manifest.name` to the adapter's
   name, then give the executable the matching `timneh-adapter-<name>` name in
   its `[[bin]]` entry. The adapter names `check` and `kit` are reserved.
3. Implement [`Adapter`](../adapters/kit/src/lib.rs). Use `manifest` to
   describe the source, setting schema, record kinds, and capabilities. Use
   `check` to verify the settings and source access. Use `collect` to read
   the source and emit records from the supplied cursor. If the settings name
   files the owner prepares, such as credentials, implement `ready` to report
   which of them are present and usable, by name only. Call
   `timneh_adapter_kit::run` with your implementation from `main`.
4. Build your executable and run `timneh-adapter-check` with its path and a
   synthetic source that has enough records to exercise pagination. For a
   source that can follow a file, repeat the append test on a disposable file.

Give each record a stable key so a retry represents the same source item.
Write each thread with its `started_by` field before that thread's first
record in every call. Use `call.full()` to respect limits and write a cursor
after the last emitted record, including on graceful shutdown. Keep the
reading position in the cursor so the collector can resume from it.

The journal example treats each complete, nonblank line of one append-only
file as a message. It uses byte offsets as keys within the file and keeps a
short hash in the cursor to detect rewrites near the last reading position.
When adapting the pattern for editable sources, use the source's stable
item IDs if it provides them.

To see the resulting records in a test node, follow the
[journal adapter walkthrough](../examples/journal-adapter/README.md).
To propose an adapter, include a synthetic fixture and the checker results
with your pull request. See [Contributing](../CONTRIBUTING.md).
