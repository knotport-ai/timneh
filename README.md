<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/timneh-logo-dark.png" />
    <img src="assets/timneh-logo.png" width="475" alt="Timneh" />
  </picture>
</p>

<p align="center">
  <strong>Timneh is a context network<br />
  with a portable, extensible, privacy-preserving context transport pipeline<br />
  for not only a person and not only personal agent.</strong>
</p>

Adapters bring information from the sources you choose into your node.
You can read it elsewhere and decide what to share with another person.

This repository holds the developer kit: the JavaScript and TypeScript SDK,
the adapter kit, the official adapters, examples, integration contracts,
the agent skill and the `timneh` npm installer. Its releases also publish
the packaged Timneh node, a free download under its own terms (see
[License](#license)).

## Run your own node

The node runs on macOS 14 or later on Apple silicon, and on Linux on x86-64
and ARM64 with glibc 2.34 or later (tested on Ubuntu 24.04 and Debian 12).
Support for Intel Macs and Windows is planned. The download includes:

- Workbench, the node's web page on your machine, and the Timneh CLI;
- contacts: pair with other people's nodes, then exchange messages and
  send files to the contacts you choose;
- collection of your sessions from Codex, Claude Code, WorkBuddy, Kimi,
  opencode and Antigravity, and search terms that let agents find saved
  context in other words;
- automatic connection of the agents on the node's machine: Codex,
  Claude Code, WorkBuddy, opencode and Antigravity;
- public access, off by default, so a phone app can use your node after
  you approve it on the node's machine;
- the context scanner, which checks an entry or a session for personal
  details before you send it to a contact.

To get started:

- [Install Timneh](docs/install.md) with the install script
  (`curl -fsSL https://knotport.com/install.sh | sh`), from an archive on this
  repository's [releases](https://github.com/knotport-ai/timneh/releases),
  or by asking your agent to use the Timneh skill. The `timneh` npm package
  and the SDK are not yet published to npm.
- [Use your node](docs/first-node.md) to confirm the node address, collect and
  read back a synthetic journal record.
- [Find an official adapter](hub/README.md) for a source you want to connect.
- [Use your node from a phone app](docs/public-access.md) by turning on
  public access and approving the app in Workbench.

By default, a running node keeps a connection to a relay operated by
Knotport so that paired nodes outside your network can reach it. See
[Relay connection](docs/install.md#relay-connection) for what the relay can
see and how to turn it off or use your own. See
[Reading and writing context](spec/data-access.md) for how the node handles
entries, sources, and permissions.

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

The code in this repository is open source, and the packaged node is not.
[LICENSING.md](LICENSING.md) lists which terms cover each folder and each
release file.

- The developer kit (the adapter kit, the official adapters, the SDK, the
  npm installer, tools, examples and documentation) is under the
  [Apache License 2.0](LICENSE).
- The agent skill in `skill/` is under the [MIT License](skill/LICENSE).
- The packaged Timneh node in this repository's releases is a free
  download under the [Timneh Node License](LICENSE-NODE.md). You may run it
  for yourself and inside your own organization, on devices you control.
  You may not distribute it, modify it, offer it as a hosted service or
  run nodes for other people or organizations, or decompile it. The
  scanner component archives are under the same terms. Third-party
  components keep their own licenses.
- The Timneh and Knotport names and logos, including the files in
  `assets/`, are not licensed for reuse.
