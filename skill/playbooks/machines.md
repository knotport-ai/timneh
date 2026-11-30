# Machines

Read this when the person asks which machines, computers or devices they
have, how many, or where their Timneh runs.

No single list holds them yet. Read every source below and answer from all
of them together; one empty source never means they have none. None of
these commands asks the person anything or makes anything. Never run
`timneh device show` for a question: it registers this device at the node.

## Every node of theirs

`timneh home --json` names this machine's home node and says whether it
runs on this machine. `timneh whoami` lists other nodes they are signed
in to under "also saved". Ask each node the commands below, adding
`--node <name>` for the others.

## The sources

| Command | What it tells you |
| --- | --- |
| `timneh device list --json` | Their computers registered at that node, by name. A computer registers the first time it approves, seals or makes a joining key, so one they use may be missing. |
| `timneh call collector_list` | Collectors. Each runs on one of their computers and is named after it unless they renamed it; `last_used_at` is when it last sent. |
| `timneh agents --json` | Agents connected to that node: `origin` `local` is a program on one of their computers (Codex, Claude Code), `oauth` comes through a connector (a chat app on the web or a phone), with `approval_origin` `public` and `return_host` when it connected through public access; `last_used_at`. |
| `timneh place list --json` | Machines and sandboxes that joined: environment, state, last alive, and `resources`, which is the place's own report. |
| `timneh environment status --json` | Sandboxes made at a provider: provider, state, and the device that made it. It asks each provider for the state. |

If a command fails (not signed in, a node that cannot be reached, a
provider's program missing), say which source could not be read and that
the count may be short.

## The answer

Group it in their terms, each with a count and a few words on what it is:

1. **Their own computers.** One per computer across devices, collectors
   and local agents: a device and a collector with the same name are one
   computer, and this machine counts once. Local agents run on one of their
   computers, but the node does not say which, so never count one computer
   per agent. Say how you know each one: a registered device, a collector
   that last sent at a time, the agents connected from it.
2. **The machines that hold their nodes.** A node on this machine is this
   computer. A node elsewhere runs on a server of theirs: count it as a
   machine and say it holds their node.
3. **Machines and sandboxes that joined.** Places not removed, each with
   its resources, said to be its own report.
4. **Sandboxes at providers.** Live instances. One that joined as a place
   is the same machine: count it once.
5. **Agents through a connector.** Not a computer of theirs; name them
   apart, such as "an agent in a chat app".

For example: "You have two machines that Timneh knows: this Mac (the device
Mac, its collector sent two minutes ago, Codex and Claude Code connected
from it) and the server that runs your second node. An agent in a chat app
also reaches that node. No machine or sandbox has joined."
