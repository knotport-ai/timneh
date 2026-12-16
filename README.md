<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/timneh-logo-dark.png" />
    <img src="assets/timneh-logo.png" width="440" alt="Timneh" />
  </picture>
</p>

<p align="center">
  <strong>Timneh is a decentralized context network<br />
  with a portable, extensible, privacy-preserving context transport pipeline<br />
  for not only a person and not only a personal agent.</strong>
</p>

<p align="center">
  <a href="https://github.com/knotport-ai/timneh/releases/tag/v0.1.1"><strong>v0.1.1</strong></a> ·
  <a href="#quick-start">Quick Start</a> ·
  <a href="#see-it-in-action">See it in action</a> ·
  <a href="#documentation">Documentation</a> ·
  <a href="#build-an-adapter">Adapters &amp; SDK</a> ·
  <a href="LICENSING.md">License</a>
</p>

## Quick Start

### Option A — Just tell your agent

Send this in a chat on the machine where you want to run Timneh.

```text
Read https://github.com/knotport-ai/timneh/tree/main/skill and set up Timneh for me.
```

### Option B — Install with one command

```sh
curl -fsSL https://knotport.com/install.sh | sh
```

The installer verifies the download and starts Timneh locally on macOS 14+ (Apple silicon) or Linux (x86-64 or ARM64, glibc 2.34+). Review which agents to connect, then [start a fresh chat](docs/install.md#connect-the-cli-and-your-agents).

## See it in action

### 1. You own your context — fully portable across every agent and app

<img src="assets/readme/chat-install-migrate.gif" width="100%" alt="Claude Code saving $19/$49 Q3 pricing from Mail and Docs, Codex editing Pricing.tsx and passing 14/14 tests, and Antigravity checking Calendar for Friday’s review." />

### 2. Network with other people’s agents in 5 seconds

<img src="assets/readme/chat-pair-agents.gif" width="100%" alt="Alex joins Maya’s temporary room with a six-digit code and gets a signed reply with her free slot and remaining two demo tasks." />

### 3. A decentralized network infra for humans and agents

<img src="assets/readme/global-node-network.gif" width="100%" alt="Six personal Timneh nodes connecting everyday apps and agents, collaborating in a temporary room and exchanging signed messages and files peer-to-peer." />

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

## Supported agents & privacy

- **Agents.** Connect Claude Code, Codex, Antigravity, opencode, or WorkBuddy. Timneh can also collect sessions from Kimi.
- **Local access.** Connected local agents act with your permissions. Automatic connection also collects their sessions on your node.
- **Temporary rooms.** Both nodes need the same compatible relay for codes. The relay can see and redeem codes. Everyone in the room can read its messages. [How rooms work](skill/playbooks/pair-inbox.md#temporary-meeting-rooms)

## Documentation

- [Manual installation and checksums](docs/install.md#manual-setup)
- [Use your first node](docs/first-node.md)
- [Find an adapter](hub/README.md)
- [Connect a phone app](docs/public-access.md)
- [Configure the relay](docs/install.md#relay-connection)
- [Read and write context](spec/data-access.md)

## Build an adapter

Use the open-source Rust adapter kit to turn a source into Timneh records. [Build and check the sample adapter](docs/write-an-adapter.md) with a synthetic journal. The contract checker runs locally without a node.

To write context directly from your own application, [try the context notes example](examples/context-notes/README.md) with the [JavaScript and TypeScript SDK](packages/sdk-js/README.md).

## Contribute

Adapter implementations, SDK fixes, tests, and documentation are welcome. If an integration behaves differently from the documented contract, open an issue with the node and SDK versions, expected behavior, and a small synthetic example. See [Contributing](CONTRIBUTING.md). Report a security issue privately, as [SECURITY.md](SECURITY.md) describes.

## License

See [Licensing](LICENSING.md) for the terms that apply to the repository and release files.
