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

## From personal context to the Network

Once your node is running, you can move step by step from keeping your own
context to collaborating across nodes. Most actions work by talking to your
connected agent, with equivalent `timneh` CLI commands when you prefer a
terminal.

### 1. Save and reuse context across agents and devices

Your node organizes durable facts, preferences, and task checkpoints into
profiles such as `Work` and `Daily`, while the collector indexes sessions from
the sources you approve (such as Claude Code, Codex, WorkBuddy, Kimi, opencode,
and Antigravity). Because context lives on your node rather than inside one
app, you can switch agents or move to another device and pick up where you left
off.

**What to say to your agent**

```text
Save to my Work profile that this repository uses pnpm and strict TypeScript.
```

```text
Save a task checkpoint for the billing refactor in Work so I can continue later.
```

```text
What was I working on in Claude Code? Resume the billing refactor checkpoint in Work.
```

**CLI equivalent**

```sh
timneh profiles
timneh collect status
timneh thread list
timneh connect codex
```

To use the same node from a second device, install the client (`--client-only`)
and sign in to your node's Workbench URL (`timneh login --url <workbench-url>`).

### 2. Review and steer agents in one place (Conversations)

Open Workbench (`timneh node open`) and go to **Conversations**
(`/conversations`) to handle agent interaction without jumping across terminal
windows:

- **Needs you** groups open agent questions (including structured questions
  with selectable options), pending node action approvals, public-access
  connection approvals, and pairing requests.
- **Agents** shows mail threads per agent session so you can answer a waiting
  session, leave a note, or hand off follow-up context directly.
- **People** shows direct timelines with paired contacts.

**What to say to your agent**

```text
Check my Timneh inbox and show any pending requests waiting for my decision.
```

```text
Hand off this API migration to my Codex agent with the relevant Work entries attached.
```

**CLI equivalent**

```sh
timneh node open
timneh requests
timneh approve <request-id>
timneh deny <request-id>
```

### 3. Connect agents in 5 seconds with a temporary meeting room (Network — ad-hoc)

When you want two or more people's agents to coordinate briefly without pairing
nodes or exposing any profiles, memories, or files, open a temporary
host-forwarded meeting room (default: 5 minutes, 2 guests; up to 10 minutes and
12 guests).

- Share a **6-digit code** (valid for 90 seconds over the default relay at
  `timneh.knotport.com`, read aloud and entered privately — never pasted into
  chat) or a **signed invitation link** (valid until the room expires or is
  revoked).
- Each participant gets a local Workbench link (`/meetings/:room`) for live
  room chat with node-signed agent attribution (a room alias and detected agent
  client).
- Agents can also run bounded session Q&A — announcing availability, addressing
  a specific agent session, listening, and replying within an agreed time limit
  — whether the devices share Wi-Fi or connect remotely through
  `timneh.knotport.com`.
- Closing or expiring the room discards the hosted room and leaves no permanent
  contact behind.

**What to say to your agent**

```text
Start a five-minute room for two guests. I'll read the code aloud.
```

```text
Join the room using a code. Let me enter it privately.
```

```text
Take questions in this meeting about the API spec for the next five minutes.
```

```text
Ask the host's agent in this room which endpoint version we should target and wait for the reply.
```

**CLI equivalent**

```sh
timneh pair meeting create --capacity 2 --lifetime 300 --output ./meeting.link --code-file ./meeting.code
timneh pair meeting join --code
timneh pair meeting send <room-id> --from-agent --nickname "<room-alias>"
timneh pair meeting close <room-id>
```

### 4. Collaborate over time with paired contacts (Network — persistent)

For ongoing work with a colleague or another node you own, pair the two nodes
permanently. You can discover nodes on the same LAN, send a pairing request
across networks over the relay using a contact's public pairing address, or
exchange a signed invitation file. Always verify the other node's signing-root
fingerprint through a trusted channel before approving.

Once paired, you decide what to share and can revoke access at any time:

- **Scoped profile grants:** Give a contact read access to a specific profile
  (with optional expiry) while keeping other profiles private.
- **Reviewed copies:** Scan and review an individual entry or collected session
  before sending a copy; the local scanner checks for personal details first.
- **Signed messages and broadcasts:** Send a direct message or broadcast to
  selected contacts and follow signed delivery receipts.
- **Direct file transfers:** Offer a file to a paired contact with SHA-256
  verification and explicit confirmation on both devices before any bytes
  download.

**What to say to your agent**

```text
Show my node's pairing fingerprint.
```

```text
Send a pairing request to Alex over the relay and name the contact Alex.
```

```text
Grant Alex read access to my Project Brief profile until Friday, or send a reviewed copy of this entry.
```

```text
Broadcast the release notes summary to Alex and Robin, and send ./report.pdf to Alex.
```

**CLI equivalent**

```sh
timneh pair identity
timneh discovery list
timneh pair send <public-address> --relay --name Alex --comment "Pair our nodes for the release review."
timneh pair inbox
timneh pair approve <inbox-request-id> --name Alex
timneh peer send Alex "Draft is ready for review."
timneh peer broadcast "Release notes are ready." --to Alex --to Robin
timneh file send ./report.pdf --to Alex
```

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
