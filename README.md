<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/timneh-logo-dark.png" />
    <img src="assets/timneh-logo.png" width="475" alt="Timneh" />
  </picture>
</p>

<p align="center">
  <strong>Timneh is a decentralized context network<br />
  with a portable, extensible, privacy-preserving context transport pipeline<br />
  for not only a person and not only personal agent.</strong>
</p>

## Why we build Timneh

### Control all your context

With a Timneh context collector and storage node, you can connect all your
devices and access and use your personal data, including your agent chat
sessions, wherever you choose. You own your data. You decide who you share it
with and how.

### A network for context

Individuals and organizations should be able to share context safely from node
to node. You can share context without depending on a single provider’s tools,
such as Slack for messaging or Codex for sharing artifacts. We know nothing
about your data.

### A broader definition of human context

Human context goes far beyond the chat history and application data we collect
today. It includes what we do in the physical world. We want to build collectors
for all forms of embodied intelligence and help you build profiles for different
scenarios.

### A better experience with agents

We want you to be able to hand off a session to another device, pick up where
you left off in any agent runtime you love, and switch runtimes whenever you
choose. With Timneh, you can use any client as a collaboration workspace, a
messaging app, or a cloud drive.

## Get started with your agent

Open your agent on the machine where you want to run Timneh and send it this message:

```text
Read the Timneh skill at https://github.com/knotport-ai/timneh/tree/main/skill and use it to set up Timneh for me. Install the skill with Timneh's installer, not your own skill installer.
```

For any configuration question, like how to build another adapter or connect to your phone,
you can ask your agent for the most helpful information.

Prefer to install it yourself? Follow the [manual setup guide](docs/install.md#manual-setup).

## Run your own node manually

### Documentation

- [Install Timneh](docs/install.md#manual-setup)
- [Use your first node](docs/first-node.md)
- [Find an adapter](hub/README.md) or [build your own](docs/write-an-adapter.md)
- [Connect a phone app](docs/public-access.md)
- [Configure the relay](docs/install.md#relay-connection)
- [Read and write context](spec/data-access.md)

### What you can do with your node

- Manage your node in Workbench or with the Timneh CLI.
- Connect your agents, collect sessions from the sources you choose, and search saved context across sessions.
- Give a phone app access to the context you choose and revoke its access at any time.
- Pair with a contact's node to exchange messages and files. Scan entries and sessions for personal details before sharing them.

## Build an adapter

Use the open-source Rust adapter kit to turn a source into Timneh records.
[Build and check the sample adapter](docs/write-an-adapter.md) with a
synthetic journal. The contract checker runs locally without a node.

To write context directly from your own application,
[try the context notes example](examples/context-notes/README.md) with the
[JavaScript and TypeScript SDK](packages/sdk-js/README.md).

## Contribute

Adapter implementations, SDK fixes, tests, and documentation are welcome.
If an integration behaves differently from the documented contract, open an
issue with the node and SDK versions, expected behavior, and a small
synthetic example. See [Contributing](CONTRIBUTING.md). Report a security
issue privately, as [SECURITY.md](SECURITY.md) describes.

## License

See [Licensing](LICENSING.md) for the terms that apply to the repository and release files.
