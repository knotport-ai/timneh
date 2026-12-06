# Identify the client

For "this agent", "this app" or "here", identify the actual running product
from the host UI, runtime metadata or its registered configuration directory.
Check that product's MCP roster and skill locations. A model name, shared
engine, installed executable or list of Timneh's available selectors cannot
identify the current client. Refer to the product by its actual name.

Report skill status based on the evidence you can check. Reading an
attached or repository copy establishes only that the files are readable.
A copy at the client's supported skill path establishes installation.
Confirm discovery through the intended client's skill list or a new host
session. If the client lacks a supported skill mechanism, report that
limit. If discovery cannot be checked, report it as unverified.

Install the skill with Timneh's own installer, not the client's built-in
skill installer, which puts it only in that client's own folder, where
other agents and Timneh's updates do not reach it. The native installer
keeps one copy in `$HOME/.agents/skills/timneh`, which Codex reads, and
links Claude Code's `$HOME/.claude/skills/timneh` to it when Claude Code is
installed, or copies it where no link can be made. It moves a stock copy
from an agent's own folder to that layout. If a sandbox keeps the installer
from writing `$HOME/.agents/skills`, ask for that access; never install
into one agent's folder instead. Check the actual client's skill list to
verify discovery.

- For a Claude Code installed later, `timneh node update` adds the link
  unless one there was removed. Otherwise run the installer again or pass
  it `--skill claude`.
- Without the installer, copy the contents of `skill/` recursively to
  `$HOME/.agents/skills/timneh`. Keep the [SKILL.md entry point](../SKILL.md)
  with `LICENSE`, `playbooks/` and `references/` in that folder. For Claude
  Code, link `$HOME/.claude/skills/timneh` to `../../.agents/skills/timneh`.
- For another directory-based client, pass the absolute skills directory
  from the client's UI or configuration to the native installer with
  `--skills-dir`. Verify discovery in the actual client. Keep other
  clients' configuration and credentials out of the operation.

Prefer the actual client's loaded Timneh MCP binding after verifying its
live `context_schema()` result as in [node-selection.md](../playbooks/node-selection.md). An on-disk entry
may differ from the binding loaded by this session. Call its MCP tools directly for ordinary
reads and to test what this agent can access. A connector in a different client's roster
is outside this request unless the person explicitly names that client.
The `timneh connect claude` command configures Claude Code itself. A separate
desktop product stays a separate client even if it embeds the same engine or
can invoke the Claude Code executable.

When an existing binding is unavailable, use the actual client's supported
MCP setup only if the person asks to connect it and completes the applicable
approval. For a native client with no supported binding path, use the
authorized selected CLI read in [node-selection.md](../playbooks/node-selection.md) when a matching saved
owner session is available and the requested operation supports it. Say which
client lacks a binding, what node was read as the owner, or why the read could
not proceed. Keep the agent permission check tied to its own binding. Never borrow another
client's key or change its configuration to provide this fallback.

## Check the target device first

Identify the device where the node or client should run and confirm your
terminal and client are on the intended device. Check the client's skill
list and look for the CLI with `command -v timneh` on macOS and Linux.
If it is missing from PATH, check the managed native release in
[setup.md](../playbooks/setup.md) before reporting it missing. On a fresh device without a CLI
or managed release, use the matching trusted installer for the requested
scope. When setting up or checking the node itself, verify readiness on
the node host with `timneh node status` and its reported Workbench.
For client-only setup on another device, verify its own installation
and the connection to the selected node from that device. If you cannot
inspect the target device or get a compatible release, report what remains
unverified.

For same-device-only setup, use the verified loopback origin. For LAN-only
setup, use loopback on the node or a same-LAN address whose reachability
and node identity you have verified from the client. A missing local CLI,
unsupported client or failed local connection never triggers a hosted
connector, public endpoint or tunnel. Use remote setup only when the
person authorizes a remote node or cloud client.
