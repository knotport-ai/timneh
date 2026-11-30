# Timneh JavaScript SDK

This package is not yet published to npm. Use it from this repository, as
the [context notes example](../../examples/context-notes/README.md) shows.
The install command below describes how it will work once it is published.

Use Timneh's owner CLI from a Node.js application. The package includes
TypeScript declarations and has no npm dependencies. It requires Node.js 22
or newer and a trusted installed Timneh CLI. Connection and entry operations
require JSON output for `whoami` and `call`. Collector methods require
`collect` support and use the host's native owner prompt for enrollment. The
collector workflow targets native Timneh on macOS or Linux. Windows CLI
interop has not been verified. The CLI owns sign-in and token refresh. The SDK uses a
saved session selected by its full node address.

```sh
npm install @timneh/timneh-js
```

```js
import { TimnehNode } from '@timneh/timneh-js';

const node = await TimnehNode.connect({ node: 'notes@node.example' });
const page = await node.listEntries({ profiles: ['Daily'], limit: 20 });
```

Sign in as the owner with `timneh login` before connecting. An application can
pass an explicit `configDir` and a trusted CLI executable via `cli`.
For a signed-in account with no person node, `TimnehNode.create({ account,
node })` creates the requested address on its existing gateway. The host in
the address must be served by that gateway. Create reports conflicts when the
account already owns a person node. Use the native Timneh runtime installation
instructions to provision node services and an initial owner account.

## Collect a source

1. Call `listAdapters()` to see installed programs, titles, versions, local
   enrollment status, and discovery errors. Use your adapter's documentation
   to choose its input settings and understand what it reads and emits.
2. If the CLI configuration has no collector, call `initCollector(name)` once.
   Use `listSources()` to check already enrolled sources and their destinations.
   Collector methods check that the configured collector belongs to the
   selected node.
3. Choose an adapter name, destination profile, and explicit input settings.
   Call `enrollAdapter({ adapter, profile, settings, keepDays })`. The CLI
   verifies the program and settings and presents its native owner prompt
   for a new approval. A request declined, cancelled, or unavailable returns
   `approval_declined` when the CLI exits with code 4. The CLI can reuse an
   existing approval for matching scope.
4. Run `timneh collect run --once --source <source-id>` when you are ready to
   collect, using the same CLI configuration. Enrollment registers a source.
   Call `disableSource(id)` to stop that source while preserving its stored
   records. Existing retention still applies.

The [adapter Hub](../../hub/README.md) lists optional official adapters and their settings. Install each selected executable on the collector host before enrollment.

Adapter discovery uses the summary exposed by `collect adapters`. Consult the
adapter's contract manifest or documentation for reads, record kinds, and
configuration fields. The SDK does not expose a separate manifest or
effective-access summary. The CLI's owner prompt is the review of the
requested collection scope.

## Read and write entries

- `listEntries(options)` lists active entries and accepts a text query, profile,
  type and category filters, a limit, and an offset.
- `getEntry(id)` returns an entry and its versions. It checks that the returned
  entry belongs to the selected node.
- `writeEntry({ profiles, type, category, text, data })` requires at least one
  destination profile and an existing type and category. It writes an owner
  entry under the CLI session. Use `timneh --node <address> call
  definitions_list` to inspect valid names.

The owner client works with entries. Adapter uploads are collected records
with their own processing and lifecycle. Owner read and write operations use
the saved owner's authority. Use an agent connection when an application
needs agent-scoped access.

On CLI errors, `TimnehError` exposes `operation`, `code`, and, when available,
`exitCode`. Details from CLI output stay out of error messages. The CLI's
argument interface carries context text and adapter settings as process
arguments. Keep passwords, tokens, and secrets out of these inputs and use
the SDK in a trusted local environment.

See the [context notes example](https://github.com/knotport-ai/timneh/tree/main/examples/context-notes) for a runnable application.
