# Install Timneh

The native download includes Workbench and the Timneh CLI. Use the installer
on the machine that will host your node. If you already have a node, open
its Workbench URL and sign in. `timneh node status` on the node's machine
shows the URL. To use the CLI or the skill on another device, install the
client only and [connect it to that node](#connect-the-cli-and-your-agents).

## Manual setup

The node runs on macOS 14 or later on Apple silicon, and on Linux on x86-64
and ARM64 with glibc 2.34 or later (tested on Ubuntu 24.04 and Debian 12).
Support for Intel Macs and Windows is planned.

Timneh releases use tags such as `v0.1.0`. The
[release pages](https://github.com/knotport-ai/timneh/releases) list the
platform archives and their SHA-256 checksums. The links below are for
`v0.1.0`. Use the matching tag and filenames for another release.

The node download is free and is licensed under the
[Timneh Node License](../LICENSE-NODE.md), included in each archive as
`LICENSE`. That license is separate from the Apache-2.0 license of this
repository.

### Install script

Run the install script from a regular user account with a POSIX shell and
`curl`. It selects the archive for your machine, verifies its SHA-256, and
installs and starts your node.

```sh
curl -fsSL https://knotport.com/install.sh | sh
```

If you installed `native-v0.1.0`, run this install command again as the
same user with the same Timneh home to switch to `v0.1.0` and keep your
node data. The earlier updater cannot find the new tag.

To install only the CLI and skill, pass `--client-only`. To skip the
question about connecting your agents, pass `--no-connect`.

```sh
curl -fsSL https://knotport.com/install.sh | sh -s -- --client-only
```

To see what the script would download and run without installing anything,
pass `--dry-run`. It prints the release, the platform and the files with
their expected SHA-256, and changes nothing.

### Install from a downloaded archive

To check every file yourself, download these files from the release into
one folder. Download the archive for your operating system and processor,
`install-timneh.sh`, and the `.sha256` files for both.

| Machine | Archive | Checksum |
| --- | --- | --- |
| macOS, Apple silicon | [timneh-v0.1.0-darwin-aarch64.tar.gz](https://github.com/knotport-ai/timneh/releases/download/v0.1.0/timneh-v0.1.0-darwin-aarch64.tar.gz) | [.sha256](https://github.com/knotport-ai/timneh/releases/download/v0.1.0/timneh-v0.1.0-darwin-aarch64.tar.gz.sha256) |
| Linux, ARM64 | [timneh-v0.1.0-linux-aarch64.tar.gz](https://github.com/knotport-ai/timneh/releases/download/v0.1.0/timneh-v0.1.0-linux-aarch64.tar.gz) | [.sha256](https://github.com/knotport-ai/timneh/releases/download/v0.1.0/timneh-v0.1.0-linux-aarch64.tar.gz.sha256) |
| Linux, x86-64 | [timneh-v0.1.0-linux-x86_64.tar.gz](https://github.com/knotport-ai/timneh/releases/download/v0.1.0/timneh-v0.1.0-linux-x86_64.tar.gz) | [.sha256](https://github.com/knotport-ai/timneh/releases/download/v0.1.0/timneh-v0.1.0-linux-x86_64.tar.gz.sha256) |

The installer is [install-timneh.sh](https://github.com/knotport-ai/timneh/releases/download/v0.1.0/install-timneh.sh), with its
checksum in [install-timneh.sh.sha256](https://github.com/knotport-ai/timneh/releases/download/v0.1.0/install-timneh.sh.sha256).
Verify both files and run the installer from that folder. Use the Linux
archive name when running this example on Linux.

```sh
shasum -a 256 -c install-timneh.sh.sha256
shasum -a 256 -c timneh-v0.1.0-darwin-aarch64.tar.gz.sha256
sh install-timneh.sh v0.1.0 .
```

On Linux, `sha256sum -c` does the same check. Run `sh install-timneh.sh`
without arguments to list its options, which include `--client-only`,
`--no-connect` and `--skill`. The installer also installs the context
scanner archive of the release when it sits beside the node archive.

To let one script choose the archive, check it and run the installer,
download [install.sh](https://github.com/knotport-ai/timneh/releases/download/v0.1.0/install.sh) and its
checksum, [install.sh.sha256](https://github.com/knotport-ai/timneh/releases/download/v0.1.0/install.sh.sha256),
then check and run it.

```sh
shasum -a 256 -c install.sh.sha256
sh install.sh
```

If the installer asks you to add its binary directory to `PATH`, do that
before running the Timneh CLI. The directory is `~/.local/bin` unless you
set `TIMNEH_INSTALL_BIN`. Add the export to your shell profile to keep it in
new terminals.

```sh
export PATH="$HOME/.local/bin:$PATH"
timneh --version
```

### Install with npm

The `timneh` npm package is not yet published to npm. Once it is, it will
run the install script of the release its version names, after checking
the script's SHA-256. It needs Node.js 18 or newer. Until then, use the
install script above. The [package README](../packages/installer/README.md)
describes what it does.

### Relay connection

The node package includes only the address of a default relay, a remote
server operated by Knotport at `timneh.knotport.com`. While your node
runs, it looks up the relay's host name and keeps one outgoing TCP
connection to it, reconnecting if the connection drops. The relay holds a
reservation for your node so that paired nodes outside your network can
reach it, and invitations your node issues include a route through the relay. Unless
you turn on [public access](public-access.md), only traffic between nodes
uses it. Workbench, the CLI and your local agents never do.

The relay can see the peer IDs and network addresses of your node and of
nodes that connect to it through the relay, when they connect, and how
much traffic passes. It has no account or grant on your node. Another node
still needs your pairing approval to become a contact and your grant to
read a profile. Public access adds to what the relay sees and asks you to
trust its operator further; see
[What the relay sees](public-access.md#what-the-relay-sees).

The node reads these variables each time it starts and does not save them.

- `TIMNEH_P2P_ENABLED=0` turns off the default relay and any relay you set.
  The node still accepts direct connections from other nodes. Its own
  outgoing exchanges skip saved routes, direct ones included, and go only
  to each contact's pinned home address. Public access cannot work either,
  unless a relay file names the relay (below).
- `TIMNEH_P2P_RELAY` replaces the default with a relay you choose, given
  as a multiaddress such as `/dns4/<host>/tcp/<port>/p2p/<relay-peer-id>`.
- `TIMNEH_P2P_RELAY_BACKUP` adds a second relay with a different peer ID.

If a `context-channel/relay` file exists beside the node's `data` folder,
that file names the relay instead: `TIMNEH_P2P_ENABLED=0` does not turn it
off, `TIMNEH_P2P_RELAY` does not replace it, and public access can still
work through it.

To restart without the relay:

```sh
timneh node stop
TIMNEH_P2P_ENABLED=0 timneh node start
```

While a relay holds a reservation, `logs/mcp.log` beside the node's `data`
folder records `p2p_reservation_ready`. LAN discovery is a separate CLI
setting; `timneh discovery off` stops it.

### Sign in to Workbench

Check the node from a terminal on the machine that hosts it.

```text
timneh node status
```

It prints the node's state, its node address and its Workbench URL. If the
node is stopped, run `timneh node start` and check again. The node address
identifies the node to other devices.

To open Workbench signed in, run `timneh node open` on that machine. Each
link it opens signs in once and expires after two minutes. Without a
desktop session, for example over SSH, run `timneh node open --print` and
open the link it prints.

You can also open the Workbench URL in a browser on that machine and select
**Continue as local owner**. The same tab signs in when the browser runs
under the account that owns the node. If Workbench cannot confirm that, it
shows `timneh node open --print`; run it on the node's machine and open the
link it prints.

This signs in the browser without an email or password and grants no agent
access.

If you install with a custom `TIMNEH_NODE_HOME`, set the same absolute path
for later `timneh node` commands, including `timneh node open`. To choose
the first Workbench port, set `TIMNEH_NODE_PORT` before installing. An
existing node keeps its port.

On iOS and Android, open Workbench in your browser if your device can reach
the node, and sign in with [email and password](#recover-with-email-and-password).

#### Recover with email and password

To recover with your password, open `/sign-in?method=password` on the
reported Workbench URL. For an existing node, use your existing account.
For a new node, use the owner credentials in `default-account.env` in the
node's data folder: `~/.timneh/node/data`, or `data` under a custom
`TIMNEH_NODE_HOME`. Open the file in a text editor and enter its
`TIMNEH_DEFAULT_EMAIL` and `TIMNEH_DEFAULT_PASSWORD` in the sign-in form.
Keep them out of terminal output and chat.

### Connect the CLI and your agents

To use the CLI, sign in separately with the Workbench URL. The command asks
for your account. If you have only signed in to Workbench as the local
owner, find your account file under
[Recover with email and password](#recover-with-email-and-password).
Then confirm which node the session uses.

```sh
timneh login --url <workbench-url>
timneh whoami
```

On the node's machine, connect a local agent with
`timneh connect codex` or `timneh connect claude`. Add
`--node <workbench-url>` if you have more than one session. The command
shows what it will change and asks you to confirm. A local agent acts with
your full access. Start a new agent session afterwards. For a remote
client, see [Connecting this agent](../skill/playbooks/setup.md#connecting-this-agent).
To use your node from the Claude or ChatGPT phone app, turn on public
access and approve the app in Workbench on the node's machine, as
[Use your node from a phone app](public-access.md) describes.

### Connect agents automatically

The installer asks once, in the terminal, whether the agent hosts on the
node's machine (Codex, Claude Code, WorkBuddy, opencode and Antigravity)
connect to the node automatically. It shows the hosts found and what
connecting each one writes: a local agent of its own, its key, the
instruction block, the permission rules and the notice hooks. Each agent
connected this way acts with your full access, without asking for approval.
This includes agent hosts installed later. A host you connected yourself stays as it is. On
macOS a yes is confirmed in the system prompt. Pass `--no-connect` to skip
the question; a program that runs the installer for you should pass it.

Automatic connection also collects each connected host's sessions into the
private Sessions profile, unless a source on the device already reads that
folder.

| Command | What it does |
| --- | --- |
| `timneh agents auto` | Shows whether automatic connection is on and the state of each host. |
| `timneh agents auto on` | Shows the plan and asks you to confirm, then connects the hosts. |
| `timneh agents auto off` | Stops automatic connection on this device. Agents already connected stay connected. |
| `timneh agents auto off claude` | Turns one host off: revokes its automatic agent and removes what Timneh wrote for it. A host you connected yourself stays connected until `timneh disconnect claude`. |
| `timneh agents auto on claude` | Turns that host on again. |

A host you turned off, disconnected or revoked in Workbench stays off; no
later scan connects it again.

Then [collect and read back a synthetic record](first-node.md).

## Tell your agent

Paste this into your agent chat.

> Read the Timneh skill at https://github.com/knotport-ai/timneh/tree/main/skill and use it to set up Timneh for me. Install the skill with Timneh's installer, not your own skill installer.

An agent's own skill installer puts the skill only in that agent's folder,
where your other agents and Timneh's updates do not reach it. Timneh's
installer puts it where every agent finds it.

### Install the skill with the installer

The installer keeps one copy of the skill in `~/.agents/skills/timneh`,
which Codex reads. Claude Code reads only its own folder, so when Claude
Code is installed the installer links `~/.claude/skills/timneh` to that
copy (`$CLAUDE_CONFIG_DIR/skills/timneh` when that is set). Where a link
cannot be made, as on Windows without Developer Mode, Claude Code gets a
copy and the installer says so. `timneh node update` refreshes the one copy,
leaves the link in place and links a Claude Code installed later, unless
you removed its link. Pass `--skill claude` or `--skill all` to
add the link even before Claude Code is installed, or `--skill codex` for
the shared copy alone. An earlier copy in `~/.codex/skills/timneh` or
`~/.claude/skills/timneh` moves to this layout.

To install the skill without the installer, copy the contents of the
[skill folder](../skill/) recursively to `~/.agents/skills/timneh`, confirm
that it contains `SKILL.md`, `LICENSE`, `playbooks/` and `references/`, and
link Claude Code to it:

```sh
mkdir -p ~/.claude/skills
ln -s ../../.agents/skills/timneh ~/.claude/skills/timneh
```

For another directory-based client, copy the folder into its skills
directory as `timneh`, and reload the client's skill list if needed. To
pack the skill yourself, run
`python3 scripts/package_skill.py VERSION OUTPUT_DIRECTORY`. The same
`skill/` folder always packs to the same bytes.

## Remove Timneh

Run these on the node's machine. Run `timneh disconnect HOST` first for
each agent host you connected by hand.

```sh
timneh agents auto off
timneh collect stop
timneh node stop
timneh node backup ~/timneh-backup   # optional: a private copy of your data
```

`collect stop` removes the collector's login job and `node stop` the
node's. Then delete the files. `~/.timneh` holds every node home in its
default place, with its data.

```sh
rm -rf ~/.timneh ~/.config/timneh
rm -f ~/.local/bin/timneh ~/.local/bin/timneh-node
rm -rf ~/.agents/skills/timneh ~/.codex/skills/timneh ~/.claude/skills/timneh
```
