# Setting up Timneh

Read this when the Timneh tools are not connected or sign-in fails, when you
connect this agent for the first time, when the person asks where their data
is kept or wants to change it, when they connect another machine, when they
ask which agents are connected or to connect agents automatically, and when
they ask to install or get started with Timneh.
Use [client-host.md](../references/client-host.md) to identify the actual client before choosing install or MCP commands.

## Get started with Timneh

Treat "Help me get started with Timneh" as personal setup. Ask one question
at a time, use answers already given, and run the steps you can on this
device. Honor requests to stop. An explicit node-only or create-only
request ends at verified readiness.

1. Check the target device, client and local runtime in [client-host.md](../references/client-host.md).
   Verify local readiness and resolve the node address with
   [node-selection.md](node-selection.md).
   For local or LAN-only setup, verify the route to the intended node
   before checking sign-in. On Windows, use `timneh whoami` to identify the
   signed-in session when home routing is unavailable.
   If the intended home is unclear, ask "Do you already have a Timneh node
   to connect to, or should we create one on this device?" When adding a
   client, reuse the existing node and ask for its address only if unknown.
2. If they choose a new node, follow native setup. The installer generates
   the node's peer identity. Report its address when the listener is ready.
3. Reuse an approved connection. For a requested connection, follow
   Connecting this agent after verifying the client and node. During full
   onboarding, offer the connection separately if the person has yet to
   decide. If unsupported, report the blocker and continue eligible collection.
   To connect every agent host on the device, follow Connect agents
   automatically below.
4. Start eligible local chat collection with [collecting.md](collecting.md). If the chosen
   home needs owner sign-in, follow [native-sign-in.md](native-sign-in.md) for its verified
   local credentials or guide the person through browser sign-in. Recheck
   the owner session and resume collection in the same setup.

## Install Timneh on this device

Check the target device and local installation with
[client-host.md](../references/client-host.md). When the person supplies the skill and asks you to install it, install both
the skill and the native `timneh` CLI for the current user. That request
authorizes local installation. Use the terminal on the device that will
run the skill. For an explicit skill-only request, install just the skill.

1. If the person supplied Timneh release files, verify that they came from
   [Timneh releases](https://github.com/knotport-ai/timneh/releases) and
   match each file's SHA-256 against the `.sha256` file published beside
   it. Use the installer for your operating system and CPU only. For a
   client on a device that will not host the node, run it with
   `--client-only`. Run it yourself unless the device gives you no
   terminal access.
2. Install the [Timneh skill folder](https://github.com/knotport-ai/timneh/tree/main/skill)
   using the client's repository installer, selecting the path `skill` and the
   installed name `timneh`. For a directory-based client, copy the contents
   of `skill/` recursively to its skills directory under `timneh/`. Keep
   [SKILL.md](../SKILL.md), `LICENSE`, `playbooks/` and `references/` in that
   folder. Preserve customized copies unless the person approves replacing
   them. For a skill-only request, check discovery or report why it cannot be
   verified, then stop. For ordinary setup, reuse a compatible CLI or use
   the matching native installer from [Timneh releases](https://github.com/knotport-ai/timneh/releases).
3. Verify the installed entry point and resolve its playbook and reference
   links from the installed folder. Check whether the actual client discovers
   the skill. If it needs its own copy, use the verified client path in
   [client-host.md](../references/client-host.md). Run the installed binary with
   `--version`, using its absolute path if needed. Report the skill
   location, CLI path and version and tell the person if a new session is
   needed for the agent to see the skill.

After ordinary installation, start collection for a verified signed-in
personal home. If home selection, creation or owner sign-in is needed,
continue with Get started above. Resume collection when verified. For an
explicit client-only, skill-only or files-only install, stop after verifying
the requested files. For invitation requests, follow [pair.md](pair.md).

## Native setup

Use the [installation guide](https://github.com/knotport-ai/timneh/blob/main/docs/install.md#manual-setup) for platform requirements, installer
verification and PATH. Release files are available once listed on the
release page. Use `--client-only` for client files alone.

For an existing node, reuse its home and install only missing client
pieces. On macOS and Linux, check `client-current` under the native
home's `versions` directory; verify the release metadata, checksum
marker, CLI and skill before using them. For a new node, follow the
approved release instructions and preserve existing homes and data.
Use the same absolute `TIMNEH_NODE_HOME` with later commands if customized.
Use the reported URL for its port. When you run a native installer whose
usage lists `--no-connect`, pass it: its question about connecting agents
is for the person at a terminal. Offer automatic connection afterwards, as
Connect agents automatically below describes.

On the node's own device, run `timneh node status --json` for the intended
home and confirm its loopback Workbench loads. Report the peer address
and a clickable `/sign-in` link on that Workbench URL. On macOS and Linux,
the person selects **Continue as local owner** there and the same tab signs
in. Follow [native-sign-in.md](native-sign-in.md) if Workbench shows a command, for a Windows
node, for recovery or for a separate CLI sign-in. For LAN access checks, follow
[node-selection.md](node-selection.md) after verifying local readiness.

When reporting a new node, tell the person that while it runs it keeps one
outgoing connection to the default relay, a remote server operated by
Knotport, so paired nodes outside their network can reach it. The relay
sees peer IDs, network addresses, connection times and traffic volume. It
does not carry Workbench or CLI traffic, and it carries no agent traffic
unless the owner turns on public access, which lets agents they approve
reach the node's MCP address through the relay. Public access is off by
default; see [Use your node from a phone app](https://github.com/knotport-ai/timneh/blob/main/docs/public-access.md)
and, for what you may do, Public access in [surfaces.md](../references/surfaces.md).
To turn the relay off or use their own relay, follow
[Relay connection](https://github.com/knotport-ai/timneh/blob/main/docs/install.md#relay-connection).

## Upgrade a node

For a requested upgrade of a native node, work on the node's own device and
identify the exact node first with [node-selection.md](node-selection.md).
Record its version with `timneh --version` and `timneh node status --json`.
Offer a backup before upgrading: `timneh node backup <directory>` saves an
offline copy in a folder the person chooses, and needs the node stopped
first with `timneh node stop`.

Run `timneh node update` for the newest release from
[Timneh releases](https://github.com/knotport-ai/timneh/releases), or
`timneh node update <release-tag>` for the release the person names. The
node keeps its data, identity, contacts and pairing. Report the version
and state afterwards from the same two commands, and run
`timneh node start` if the node is stopped. If the update fails, stop
and report its output; do not work around it. An upgrade grants no profile
access, approves no adapter or agent, and changes no other home. Then
check the installed skill as in Install Timneh on this device above.

## Commands that change a node or agent connection

Preview the exact command once without `--yes` in a non-interactive session.
Read the full output, including stderr in JSON mode. Exit 2 can signal a
preview awaiting confirmation or a usage error. Require a complete plan,
verified scope and no validation errors. Report blockers and keep approval
pending if any check fails. Never replay a usage error with `--yes`.
Resolve required choices and show the client or device, node, and affected
access or data once. Keep credentials private. Run the exact plan with
`--yes` for a clearly requested or ordinary setup change. The device prompt
is the approval. On exit 4, report whether approval was declined, cancelled,
unanswered or unavailable, as observed. Wait for a requested retry.
For collection, see [collecting.md](collecting.md).

## Connecting this agent

Identify the requested client with [client-host.md](../references/client-host.md) and check its own MCP
roster for a matching approved entry first. Follow that guide for any
other native host. Never claim to have saved or read anything without a
successful call. For Codex or Claude Code on the node's own machine:

1. Preview the supported command for the verified client,
   `timneh connect codex` or `timneh connect claude`, without `--yes`.
   For a resolved local node, use its configuration directory and pass
   `--node <origin>` to both runs. Reuse a client binding that already
   matches. Present the plan once. The local agent gets the owner's full
   access and can act without further approval prompts from the node.
   The command also adds the Timneh block to the client's instruction file.
2. Tell the person the device prompt will name the client, node and
   connection scope. Run the command with `--yes` to ask for approval.
   After approval the command creates the agent, saves its key to the
   client's configuration without printing it, and adds the block.
3. If exit 3 means no sign-in is saved, follow [native-sign-in.md](native-sign-in.md) for the
   verified native target, then retry the requested connection without
   skipping its plan or device approval. If interactive sign-in is needed,
   resume the connection after the person signs in.
4. Check the connection with the client's MCP listing. In a new session
   of that client, verify the loaded binding as in [node-selection.md](node-selection.md).
   Report the binding as unsupported or unverified if you cannot confirm it.

If you cannot run commands, give the person that command instead.
Use the verified in-scope node's MCP address for `<mcp-address>`:

- Codex: `codex mcp add timneh --url <mcp-address>`
- Claude Code: `claude mcp add --transport http --scope user --callback-port 38451 timneh <mcp-address>`, then `claude mcp login timneh`

If calls fail with `not_authenticated` or ask for sign-in, offer to run
that `timneh connect` command again as above; for an agent added with its
MCP address, give the person `codex mcp login timneh` or
`claude mcp login timneh` to run in a terminal.

When adding a client or device, reuse its verified personal home and follow
[collecting.md](collecting.md) for default collection. Keep a requested test home separate.

## Connect agents automatically

On the node's macOS or Linux machine, automatic connection connects every
agent host the CLI knows (Codex, Claude Code, WorkBuddy, opencode and
Antigravity) that has no Timneh entry yet, now and whenever one is
installed later. Each host gets a local agent
of its own with the person's full access in bypass mode. That agent acts
without approval prompts from the node.

When the person asks which of their agents are connected, run
`timneh agents --json`. Report the node's agents, then each host on this
device (under `"this_device"`), with its state and its sessions as printed:
connected by hand, connected automatically, not connected, off with its
reason, left alone with its reason, or not installed. Keep agents on this
device apart from apps connected through public access (`approval_origin`
`public`, such as a chat app on a phone): for each such app name the host
its access returns to (`return_host`) and when it was approved
(`approved_at`), and for two agents of the same name say what tells them
apart (`listed.detail`).

When the person asks why a host is not connected, run
`timneh agents auto --json`. It shows whether automatic connection is on,
off or not set up on this device, and each host's state. Explain the
state of that host as follows:

- "not connected": automatic connection is off or not set up, and nobody
  connected the host by hand.
- "off": the host was turned off, disconnected, revoked at the node, or
  its entry was removed by hand. No scan connects it again.
- "left alone": for example, its Timneh entry is disabled, points at
  another node, or holds a key the node refuses. Never edit that entry
  yourself.
- "not connected yet": no scan has run since automatic connection was
  turned on. `timneh agents scan --dry-run` shows what a scan would do;
  run `timneh agents scan` on the person's word.

Explain any other state as printed. Then offer the step that changes it:
turning automatic connection on, `timneh agents auto on <host>`, or
Connecting this agent above.

When the person asks to connect the agents on this device automatically:

1. Run `timneh agents auto on` without `--yes`. With no terminal it prints
   the plan on standard error, refuses with exit 2 and changes nothing.
2. Present the plan once: the node; each host found and what happens to it
   now; for each host to be connected, what the connection writes (the
   agent, where its key is saved, the instruction block, the permission
   rules and the notice hooks) and what happens to its sessions; and the
   files that gain additions. A host connected by hand stays exactly as it
   is.
3. Say plainly: "Each agent connected this way gets your full access and
   acts without asking you for approval, including agent hosts installed
   later." Ask whether to go ahead.
4. On the person's yes, tell them the system prompt will name the node and
   the hosts, then run `timneh agents auto on --yes`. Only their answer in
   that prompt goes ahead. Exit 4 means nothing changed: report whether the
   prompt was refused, cancelled, unanswered or unavailable, and do not
   retry unasked.
5. Report each host's state from the result.

Turn automatic connection off on the person's word; turning off asks no
prompt:

- `timneh agents auto off` stops it for the device. Agents already
  connected stay connected.
- `timneh agents auto off <host>` turns one host off; `<host>` is codex,
  claude, workbuddy, opencode or antigravity. It revokes the host's automatic agent and removes what
  Timneh wrote for it, and no scan connects the host again. A host
  connected by hand stays connected; say so, and run
  `timneh disconnect <host>` only if the person asks for it.
- `timneh agents auto on <host>` turns a host on again. While automatic
  connection is on, it shows what it makes and asks as `timneh connect`
  does, so follow steps 2 to 4 for it.

Never answer a terminal question yourself, type `y` into one, or wrap a
command in a pseudo-terminal to get one. `timneh agents setup` is the
installer's question for the person at a terminal; never run it. A scan
enrolls a connected host's sessions adapter into the private Sessions
profile unless a source already reads its folder; report what the plan
says about each host's sessions.

## Where the person keeps their data

When the person first chooses a home, describe where that node will store their context and sessions. Reuse an established choice when another agent connects. Offer the following placement choices when they ask to change it:

- On this machine only. The data stays private to this machine and works
  with no network. Their other devices, a phone and sandboxes cannot reach
  it, unless they turn on public access on a macOS or Linux node, as
  Public access in [surfaces.md](../references/surfaces.md) says.
- On their own node elsewhere, such as a server of theirs. Their other
  devices, a phone and sandboxes can reach it, and the data is then held on
  that server.

Run `command -v timneh` first: if it finds nothing, say in one sentence that
this is chosen on the person's own device, by their agent there. Then:

1. Run `timneh home` to see which node this machine uses now and what
   points at it. `<node>` is the node's address, such as
   `https://node.example`, or the address or email of a saved session.
2. Preview `timneh home set <node>` without `--yes` in a non-interactive
   session and show the plan once. It points the command-line session, the collector
   and the connected agents at that node, changes nothing at the node left
   behind and copies nothing between nodes. If it names missing profiles,
   ask whether to create them (`--create-profiles`).
3. Once the intended node and device-wide scope are established, say
   that a system prompt will ask to make it this machine's home, then
   run `timneh home set <node> --yes` with the options from the preview.
   For a node elsewhere, when agent sign-in is in scope, include
   `--sign-in` in the preview and approval commands. The person approves each
   agent and picks its profiles in the node's browser flow.
4. Run `timneh home` again and tell the person in a few lines what now
   points where: the session, the collector and each agent. An agent uses
   the new node from its next session.

If `timneh home set` needs a session for a verified same-device native
node, use the home-change path in [native-sign-in.md](native-sign-in.md). For interactive
sign-in, let the person enter their credentials in the appropriate
terminal or browser. Resume the approved home-change flow after sign-in.

Never move or copy data unasked. The node left behind keeps everything it
holds, and its entries stay there. Bring recent session history to the new
node only when the person asks for it, as [collecting.md](collecting.md) says: with
`--since` a few days back, so the last days come first.

While two nodes are saved, say which node an answer came from, for example
"from the node on this machine", and when something is not found, say that
it may be held in the other node.

## Connecting another machine later

On the new machine, with the `timneh` command-line tool:

1. The person signs in to their node there themselves, in a terminal,
   with `timneh login --url <origin>` using the verified route. For LAN
   access, run the pinned second-device check in [node-selection.md](node-selection.md) first.
   Verify the node's Workbench route separately before starting sign-in.
2. Connect each agent there as in Connecting this agent above.
3. Point this machine at that node as in the steps above, and report the
   result of `timneh home`.
4. Turn on the collector there as [collecting.md](collecting.md) says.

Nothing held on the earlier machine is copied to the new one; every machine
reads the same node.
