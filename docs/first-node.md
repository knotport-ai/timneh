# Use your node

[Install Timneh](install.md#manual-setup) or use an existing node with a
compatible CLI. On the node's machine, `timneh node status` reports its node
address and Workbench URL. Open the Workbench URL and sign in. In a terminal
on the same machine, sign in with that URL, confirm which node you are using
and list its profiles.

```sh
timneh login --url <workbench-url>
timneh whoami
timneh profiles
```

## Check the node address

On macOS and Linux, you can verify the node address on the node's machine
without reading any context. The address has the form
`/ip4/<lan-ip>/tcp/<port>/p2p/<peer-id>`.

```sh
timneh home resolve <multiaddr> --json
```

To check that another device on the same network can reach the node, run
this command there with the full address from the node owner:

```sh
timneh home resolve <multiaddr> --lan --json
```

The direct dial authenticates the peer ID in the address. If the node is
unreachable on the LAN, the check reports it and does not try a saved hosted
route. Check Workbench or MCP access separately.

Paired nodes that cannot dial this address can reach the node through its
relay unless you turn the relay off. See
[Relay connection](install.md#relay-connection) for what the relay can see.

## Collect a synthetic journal

On macOS or Linux, follow the
[journal adapter walkthrough](../examples/journal-adapter/README.md) with a
test node and a separate CLI configuration. It builds the adapter, enrolls
one synthetic file with the CLI, and uploads its lines as records.

## Read records from another client

A second MCP client reads collected records with `thread_list` and
`thread_read`. It needs read access at `records` depth to the destination
profile.

- `timneh connect codex` or `timneh connect claude` connects a local agent
  that acts with the owner's access and already reads records.
- A connection approved through public access reads records on the
  profiles that hold collected sessions when you give it access to them in
  Workbench, or on a profile granted with `:records` in a terminal; see
  [Grants and modes](public-access.md#grants-and-modes).
- A client added by the node's MCP address and approved in Workbench, as
  described in [Surfaces](../skill/references/surfaces.md), gets read
  access at `entries` depth, which excludes threads. Its approval cannot
  change the depth. As the owner, grant it with the CLI, replacing
  `AGENT_ID` with the ID shown by `timneh agents` and `Work` with the
  destination profile.

```sh
timneh agents
timneh call agent_set_grants id=AGENT_ID \
  grants='[{"profile":"Work","read":true,"depth":"records"}]'
```

This call replaces all of that agent's grants, so list every profile it
should keep. `timneh --json agents` shows each grant and its depth.

To confirm which agents and people can read the profile, open
**Definitions** in Workbench, select the profile, and open **Access**. The
list shows grants without their depth. Local agents act with the owner's
access without a grant, so they are not listed.

## Next steps

To collect an existing local source, choose an official adapter from the
[adapter Hub](../hub/README.md#enroll-for-collection). For a separate
example of writing and reading entries directly from an application, see
[Context notes](../examples/context-notes/README.md).
