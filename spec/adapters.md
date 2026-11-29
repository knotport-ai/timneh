# Source adapter contract

A source adapter runs on a collector device and converts one source into threads and records. The collector enrolls the source, associates it with a destination profile, and uploads records. The adapter receives its configuration and cursor on standard input. It does not need an account on the node.

## Executable interface

Use the name `timneh-adapter-NAME`. The manifest's name must match the executable suffix. Each invocation writes UTF-8 JSON objects, one per line, to standard output. Keep diagnostic output on standard error and omit source contents from diagnostics.

| Command | Input | Output |
| --- | --- | --- |
| `describe` | None | A versioned manifest declaring the source, record kinds, required access, capabilities and configuration schema. |
| `check` | A configuration object under `config` | A result with an `ok` flag describing whether the configured input is usable. |
| `collect` | Configuration, the previous cursor or null, a record limit and a follow flag | Thread and record envelopes, followed by a cursor covering the preceding batch and a flag indicating whether more data is available. |
| `read` | Configuration and a durable reference under `at` | The referenced content or a changed or gone result, for adapters that support durable references. |
| `ready` | A configuration object under `config`, possibly incomplete, and the adapter's options | Optional. A setup report naming which configured inputs are present, readable and complete, by name only and without source contents. Adapters without one answer with the `unsupported` error. |

Emit the same record key when the same source item is read again. A collector can retry a batch after an interruption. Put a checkpoint after a complete batch so the collector can resume without skipping records. An adapter's declaration of required paths tells the owner what the adapter expects to read. Actual filesystem access depends on the privileges of the process running it.

The [journal example](../examples/journal-adapter/) shows a complete implementation. Use the [adapter guide](../docs/write-an-adapter.md) to build and check it against synthetic input.
