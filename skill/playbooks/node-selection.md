# Select and verify the node

## Resolve the intended address

Run these checks on the device whose access the person asks you to verify.
On macOS and Linux, use the trusted native CLI or another verified Timneh
CLI that supports `timneh home resolve --help`.

On the node's own device, check readiness with `timneh node status --json`
for the intended native home. A ready node reports its peer address and
separate loopback Workbench URL. A LAN address has the form
`/ip4/<lan-ip>/tcp/<port>/p2p/<peer-id>`. When only loopback is available,
report that the node is ready locally. Verify the full multiaddress or
omit it to check the local inventory:

```sh
timneh home resolve <multiaddr> --json
timneh home resolve --json
```

This lookup is local only. Each listed match answered with its PeerId on
this device. A match provides a peer address and, when available, the local
Workbench route and configuration directory. The `status` field says what
the lookup could check: `unique` is one node, `ambiguous` is several, and
`not_found` is none. `unverifiable` means another local node could not be
checked, such as a stopped test installation. When it lists one match whose
`peer_id` is in the address `timneh node status --json` reported for the
intended home, use that match and mention the unchecked node once. Keep
that selection for the request. If the local identity cannot be verified,
report the failure before using a connector. Use the complete
multiaddress when more than one local node is available.

On a second device, verify LAN access using the full multiaddress
obtained from the node owner through a trusted channel:

```sh
timneh home resolve <multiaddr> --lan --json
```

The direct dial authenticates the peer ID in the multiaddress. A successful
dial establishes peer reachability. Verify Workbench or MCP access separately.
If the command reports unreachability, say the node is unreachable from this
device over the LAN. Report a failed peer identity check if the command
identifies one. Keep the check on the LAN even when a hosted route is saved. If you cannot
run the check from the requested device, use [surfaces.md](../references/surfaces.md).
Readiness and identity checks require no context, thread or inbox reads.
For local or LAN-only setup, skip loading or calling a connector until
its route is verified within the requested scope.

For ordinary authorized remote use, `timneh home --json` describes the
saved selection, with the address in `home.node` and origin in `home.url`.
A chat or cloud host without the CLI may use the explicitly authorized node
or trusted host binding. If no selection is established, ask which node
the person intends to use. Verify the binding before node actions.

## Verify the live binding

Identify the actual client with [client-host.md](../references/client-host.md). Call `context_schema()`
directly through its loaded native MCP binding, even when it is called
`timneh`. Compare the live `node` value with the verified binding's tenant
identity before any search, listing, inbox read or write. The MCP tenant identifier
is separate from the transport multiaddress. When the host supplies a verified
signed node ID or fingerprint, compare it with the selected identity too.
A tool name, disk configuration or successful call from a different process
does not establish where this session's loaded connector points.

If the live address or identity differs, stop using that connector. Report
the mismatch and use the actual host's supported reload or, when authorized,
rebind flow. Verify the newly loaded connector before proceeding. If no
schema is available, require equivalent live identity evidence from the
host before using that binding. For a verified handoff-only binding, use
[messages.md](messages.md). Use the agent's own binding to test its permissions.
If there is no verified binding, report that the agent's access could not
be tested. Use the installed MCP and CLI interfaces for all reads. Keep
credentials in those interfaces and avoid Python HTTP wrappers, credential
file parsers and direct database calls.

## Use an authorized owner fallback

When the person authorizes an owner read on the selected node, use a supported
CLI operation with a saved session for the verified origin within its
resolved configuration directory. If resolution returns no configuration
directory, there is no selected CLI profile for this route. Pass the
directory as `TIMNEH_CONFIG_DIR` in the runner's process environment,
keeping the command plain. Select the origin explicitly with `--node`
even if that directory has a current session.
Start with:

```sh
timneh whoami --node <origin> --json
```

Verify the reported tenant identifier against the selected binding before
continuing. Keep both selectors for each subsequent CLI action.
Report which node you used and whether the read used the agent's native
MCP binding or the CLI owner session. An owner result cannot establish
access for the agent. Resolution alone does not authorize a new client grant, persistent reconfiguration or
sign-in. Use the connection steps in [setup.md](setup.md) only when the person requests
that client connection. If a native client has no verified binding or supported
connection path, report that state. Never copy a key from another client.
