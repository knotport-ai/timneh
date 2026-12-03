# Use your node from a phone app

Public access lets the Claude and ChatGPT apps use your node as a remote
MCP connector, so an agent in the app on your phone can read and save
context. Your node stays on your machine, and TLS ends there. The
connections pass through a relay, so using public access means trusting
whoever operates that relay; see
[What the relay operator can do](#what-the-relay-operator-can-do). Public
access is off unless you turn it on.

## Turn it on or off

Turn it on from the machine that hosts the node, while the node is running.

```sh
timneh node public on
```

The command says what becomes reachable and what the relay sees, then
confirms that you turn it on yourself. Nothing changes until you do.

- On macOS your system's prompt (fingerprint, watch or password) asks,
  also when you run the command in a terminal. You can ask your agent to
  turn it on: it shows you the same explanation and runs the command, and
  the prompt asks you.
- On Linux, which has no such prompt, run the command in a terminal
  yourself and type `y` at `Turn public access on? [y/N]`. An agent cannot
  turn it on for you there.

Turning it on can take a minute. It restarts the node's MCP server briefly,
so a call an agent makes at that moment may fail. The command then prints
the status. The setting is saved with the node and stays on across
restarts. Restoring a backup does not change it.

```sh
timneh node public status
```

```text
Public access: ready
Public MCP address: https://<node-id>.<relay suffix>/mcp
Certificate: valid until <date>
```

`timneh node status` shows the same lines. Add `--json` to either command
for the full state. Until public access is ready, the first line says what
it waits for, such as the relay's confirmation or the first certificate.
If public access failed or cannot work, the first line says why, and
`timneh node public status` exits with an error. If turning it on fails,
`timneh node public on` says why and whether the setting is on or off, and
exits with an error.

To turn it off:

```sh
timneh node public off
```

It asks nothing, and it also works while the node is stopped: the node then
starts without public access. On a running node it restarts the MCP server
briefly. While public access is off, your node accepts no connections for
its public address. Turning it off revokes no one: agents you approved stay
approved and can connect again when you turn it back on. To shut an agent
out, [revoke it](#revoke-an-agent).

### What it needs

Public access needs the relay connection described in
[Relay connection](install.md#relay-connection). With the default relay or
`TIMNEH_P2P_RELAY`, it cannot work while the node runs with
`TIMNEH_P2P_ENABLED=0`. A `context-channel/relay` file wins over that
variable, so with one, public access can still work.

It uses four more loopback ports after the node's five: 7465 to 7468 with
the default port 7460. If you chose another port with `TIMNEH_NODE_PORT`,
the four follow it, and that port must be at most 65527. All of them listen
on the loopback address only. Callers reach port 443 of your public name,
which the relay serves.

With a relay of your own (`TIMNEH_P2P_RELAY`), set `TIMNEH_PUBLIC_SUFFIX`
to the DNS suffix that relay serves, and your public address ends in that
suffix. With a `context-channel/relay` file, write the suffix to
`context-channel/public-suffix` beside it, or set the same variable.

## Your public address

With the default relay, your public MCP address is:

```text
https://<node-id>.timneh.knotport.com/mcp
```

With a relay of your own, it ends in that relay's suffix instead. The node
id is your node's peer ID written in lower-case base32, 61 characters long.
It is derived from the node's network identity, so nobody registers the
name. A relay that follows its rules sends connections for the name only to
the node that holds that identity. The relay decides where connections go,
so what protects your traffic is TLS with your node's certificate, within
the limits in
[What the relay operator can do](#what-the-relay-operator-can-do).

The address stays the same when your node restarts. It depends only on the
network identity and the relay's DNS suffix, so public access works only
while your node is connected to that relay.

The address is not secret. Certificate authorities publish every
certificate they issue in Certificate Transparency logs, which anyone can
search, so your public name is listed there as soon as your node's first
certificate is issued. Anyone can then find the address and open
connections to it. Until you approve them, they reach only the sign-in
endpoints and the approval page.

### Keep the identity

The address changes if the network identity is lost. The identity is the
file `context-channel/identity` beside the node's `data` folder:
`~/.timneh/node/context-channel/identity` on macOS and Linux, or under a
custom `TIMNEH_NODE_HOME`. The same file decides the peer ID that paired
nodes know. If you lose it, your node gets a new public address and you add
the connector again in each app. Whoever holds the file can receive
connections for your public address and obtain a certificate for it, so
keep any copy private.

`timneh node backup` copies the `data` folder. That includes
`data/public-gateway`, which holds your node's certificate, its key and its
certificate authority account; restoring them saves asking for a new
certificate. The backup does not include the identity, so keep a private
copy of `context-channel/identity` with it.

## How a request travels

1. You ask the agent in the app. The app's provider calls your public
   address from its own servers, not from your phone.
2. The relay receives the caller's TLS hello, which is not encrypted: the
   name the caller asks for and the caller's TLS parameters. It uses only
   the name, to find your node. It passes the still encrypted connection to
   your node over the connection your node already keeps to it.
3. Your node's public gateway ends TLS with your node's own certificate. It
   is separate from the local gateway that Workbench and your local agents
   use, and nothing that arrives through it counts as local. It serves only
   the MCP endpoint, the sign-in endpoints agents use and the approval page.
   Every other path answers "not found".
4. Your node checks the agent's sign-in. A call to `/mcp` needs a token
   issued for your public address to an agent you approved. Local keys are
   refused.
5. The MCP server runs the call within that agent's grants and mode, and
   the answer goes back the same way.

## What the relay sees

With public access off, the relay sees what
[Relay connection](install.md#relay-connection) lists. With it on, the
relay also sees:

- your node's public name, in every connection. The name is your node's
  peer ID in another spelling;
- the rest of each caller's TLS hello, such as the TLS versions and
  ciphers it offers;
- the addresses of the servers that call you, which shows which AI
  services you use;
- when each call happens, how long it lasts and how many bytes go each way.
  Timing and sizes can show when you use the connector and roughly what
  kind of call ran.

The relay can refuse, delay or drop any connection. It could also report a
false caller address to your node; your node uses that address only for
limits and logs, never to grant anything.

A relay that only forwards cannot see the content of calls, the agent's
tokens or your context: it is given no certificate or key for your name,
and it has no account or grant on your node. What it keeps of what it sees
is up to whoever operates it. The relay and your node limit how many
connections arrive at once.

### What the relay operator can do

Using a relay means trusting whoever operates it and whoever controls the
DNS name of its suffix; for the default relay, that is Knotport.
Connections to your public name arrive at the relay, and the name is in the
DNS zone of the relay's suffix. Whoever controls the relay or that zone can
pass a certificate authority's check for your name and obtain a second
valid certificate for it. With it, they could read or change your public
traffic, including the agent's tokens. Such a certificate would appear in
the Certificate Transparency logs, which anyone can search for your name,
but nothing prevents its issue. Passthrough protects you against a relay
that only forwards, not against one that actively attacks. A stolen token
reaches only what that agent may do, and every call is in your node's
audit log.

Everything your node returns to a connected agent is processed by that
agent's provider.

## Certificates

When you turn public access on, your node obtains a certificate for its
public name from a public certificate authority and renews it
automatically. The certificate authority checks the name through the relay,
so the first certificate needs the node online and connected to it. The
private key stays on your machine. Unless you set a contact address
yourself with `TIMNEH_PUBLIC_ACME_EMAIL`, your node's account with the
certificate authority has none, and no email of yours is sent to it.

Until the first certificate is issued, callers get a TLS failure and the
status says the certificate is pending. If it cannot be obtained, your node
tries again after growing pauses, and `logs/public-gateway.log` beside the
node's `data` folder records why.

### One domain for every node

With the default relay, every public name is under the same registered
domain, `knotport.com`, and that has two consequences.

- The certificate authority sets one weekly limit on new certificates for
  that domain. Every node's first certificate counts against it, yours and
  other people's alike; renewals do not. When other nodes have used up the
  limit, your first certificate waits until the limit allows another, which
  can take days.
- A browser treats every name under that domain as the same site. Your
  public address therefore sets no cookies and reads none, and serves only
  the MCP endpoint, the sign-in endpoints and the approval page. Do not
  treat it as a place to host anything else.

## Add the connector

Add your public MCP address, as `timneh node public status` shows it, as a
custom connector in the app. The providers change these screens often, so
look for custom connectors in the app's settings.

- In Claude, add a custom connector with your node's MCP address from the
  settings on the web or in the desktop app. It then appears in the phone
  app.
- In ChatGPT, custom MCP connectors are created on the web. Whether you can
  create one depends on your plan.

## Approve a connection

When the app connects for the first time, it opens a page on your public
address that shows a short code, such as `ABCD-EFGH`, and waits. There is
no password form on the public address, and nothing is typed on the page.
The code waits five minutes. Approve it on the machine that hosts the node,
in Workbench or in a terminal. An agent never approves a connection for
you.

The rule: approve only a code shown on your own device for a connection you
just started, because one click hands the chosen access to whoever holds
that page. Never approve a code someone sent you. Someone else can start a
connection to your node from their own account in the same app; the page
then opens in their browser, and your node shows the same app name and
return host as a connection of your own. The return host tells you which
service receives access, not whose account in it.

### In Workbench

Open Workbench on the node's machine, signed in as the owner (for example
with `timneh node open`). The waiting connection appears on the
**Approval** page by itself, with:

- the code, to compare with the one on your phone;
- the app's name, as the app gives it;
- where its access goes, the return host, with a notice when it is the
  first connection to that host from your node;
- when and from where the page was opened, as the relay reported it;
- what else its scopes let it read, such as your account's email address;
- for an agent your node knows, what it holds now;
- the access to give per profile: None, Read, or Read and write.

Work and the profile that holds your collected sessions start at Read and
write; every other profile starts at None. Choose the access and press
**Approve** or **Decline**. The page on your phone continues by itself.
Workbench raises no system prompt of its own: the approval rests on your
signed-in session on the node's machine.

### In a terminal

To see what asks to connect, without changing anything:

```sh
timneh node connection <code>
```

```text
Code: ABCD-EFGH
Client: <agent name> (self-declared)
Operator: <operator> (self-declared)
Scopes: <scopes>
Known agent: no, a new agent
Page opened: 12 s ago, from <address> (as reported by the relay)
Collected sessions in: Sessions
Expires in: 280 s

Returns to: <host>
  Approving hands this agent's access to <host>: the browser goes there with the authorization.
  First connection to <host> from this node.
```

The name and the operator are self-declared: whoever registered the agent
chose them, and the terminal shows them as given. When no operator was
declared, the line says `none declared`, or names one taken from the
agent's address and says so. `Known agent` says whether your node has seen
this agent before, in which state and, for a known agent, with which
grants. `Page opened` says how long ago the page asked for its code, and
from which address as the relay reported it; the relay could report a false
one. `Collected sessions in` names the profiles your collected sessions are
kept in. `Returns to` is where the browser is sent after approval, apart
from the rest, with whether your node has approved that host before. You
can give the code to your agent and ask it what wants to connect; it runs
this command for you.

To approve, name each profile the agent may read (`r`) or read and write
(`rw`), once each. `:records` after either also lets the agent read that
profile's collected sessions:

```sh
timneh node approve-connection <code> --grant Work:rw --grant Sessions:rw:records
```

On macOS the system's prompt first names the code, the host the agent
returns to, whether this is the first connection to it, and the grants.
The terminal then shows the same lines as above and the grants, and asks
once, the same for every host:

```text
Approve only a code on your own screen, from a connection you just started.
Approve this connection? [y/N] y
Connection approved in ask mode. The page that shows ABCD-EFGH continues by itself.
```

After a yes your node approves at once, and the page returns to the app.
On Linux the terminal question is the only check, and any program running
as your user could answer it, so there approval is only as strong as your
account on that machine.

These options set what the agent gets:

- `--grant <profile>:r` or `--grant <profile>:rw`, once for each profile,
  with `:records` added to also read that profile's collected sessions;
- `--purpose <text>`, recorded with each grant;
- `--shared-access`, which also lets the agent read what other people share
  with you.

### Decline

Refuse a request you did not start, or one whose return host is not the
app you are using: press **Decline** in Workbench, or run:

```sh
timneh node deny-connection <code>
```

The page then says the connection was declined. If you answer no at the
terminal question instead, nothing is approved and the code keeps waiting
until it expires, so you can approve it with other grants. A code works
once. If you decline it or it expires, start again from the app. Because
you approve on the node's machine, you can add a connector only while you
can use that machine.

### Grants and modes

The access you choose becomes the agent's grants exactly, depth included,
also for an agent that was connected before: a grant not given again is
gone. In Workbench, Approve waits until at least one profile has access. In
a terminal with no `--grant`, the agent gets no profile grants and reads no
profile until you grant one with `timneh call agent_set_grants`. Grant a
phone agent only what you need from your phone, such as read on a few
profiles and write on one. A grant lets the agent read entries. To let it
read collected sessions too, so it can continue earlier work, give it
access to the profile that holds them in Workbench, or add `:records` to
the grant in a terminal. To change a depth later, see
[Read records from another client](first-node.md#read-records-from-another-client).

Whatever its grants, an agent approved with the `email` or `profile` scope
can read your node account's email address through the standard sign-in
`userinfo` endpoint, and with `profile` other account details, such as a
name. **Can also read** in Workbench and the `Scopes` line show what it
asks for. With neither, it gets only
the account's id. On a native node that email is a generated address,
unless you set your own before the node first started.

Each agent also has a mode for owner operations, the operations that
change the node itself, such as its profiles, agents, grants and sharing.
An agent approved through public access starts in `ask` mode, also one that
was in `bypass` mode before: its owner operations wait until you approve
them in Workbench under **Approval** or with `timneh approve`. To change the
mode later, on the node's machine:

```sh
timneh agents mode <agent> bypass
```

`<agent>` is the agent's exact name or its id, as `timneh agents` lists it.
`bypass` gives the agent your access in the agent tools on this node, wider
than its grants, without asking you first: its context tools see every
profile, and it runs owner operations as you would. Use `ask` to switch it
back. Every call is recorded in your node's audit log.

### Revoke an agent

Revoke a connected agent in Workbench under **Agents**, or with the CLI.

```sh
timneh agents revoke <agent>
```

Revoking disconnects the agent. From its next call on, it sees nothing. It
gets nothing back by itself, even if the app still holds a token or signs
in again. To let it back in, connect again from the app and approve the new
code. Workbench and the terminal then show it as revoked, and approving
connects it again with exactly the access you choose.

## What a connected app can do

An agent connected through public access can use these tools, within its
grants:

- `context_schema`, `context_search`, `context_write`, `context_update` and
  `context_delete`;
- `session_environment_list` to discover visible session environments;
- `thread_list`, `thread_search` and `thread_read`, on profiles granted
  with their collected sessions;
- `message_send` and `message_read`.

Your node refuses every other tool there, whatever the agent's grants.
This includes saved tasks and checkpoints, the summary of arrivals from
other nodes, `environment_list`, `environment_get`, groups and node
management. The app has no `timneh` program.

To hand work from your phone to an agent on a computer, ask the agent in
the app to hand it off. It reads the sessions the work came from, writes
one `action` entry that says what was done, where, the outcome and what is
left, in a profile it may write, and sends a message to the agent you name
with a reference to that entry. That agent reads it with `message_read`.

## Lost phone or app account

Whoever holds your phone or your account in the app can use the connector
with everything the agent you approved may do.

1. [Revoke that agent](#revoke-an-agent) on the node's machine. A token
   the app already holds then gets nothing.
2. `timneh node public off` stops calls through your public address at
   once, but revokes no one: turning public access on again lets every
   approved agent back in. Revoke first.
3. Once the phone or account is yours again, connect again from the app and
   approve the new code.

## What stays local

These stay on your machine and never work through the public address:

- Workbench, including its Approval page for agent requests and public
  connections;
- approving a connection, which works only on the node's machine, in
  Workbench or a terminal ([Approve a connection](#approve-a-connection));
- local keys: agents you connected with `timneh connect` keep using the
  local address;
- the local owner sign-in, **Continue as local owner**;
- collectors and their uploads.

## When it does not work

The app shows the connector as failing when:

- the computer that hosts the node is asleep, off or offline. A laptop with
  its lid closed is usually asleep;
- the node is stopped;
- public access is off, or it cannot work, for example because the node
  runs with `TIMNEH_P2P_ENABLED=0` and has no `context-channel/relay` file;
- public access is not ready yet, for example while the first certificate
  is pending;
- the relay cannot be reached;
- the connector retried its sign-in too often: your node limits how often
  each caller may register, sign in and use the approval page, so a short
  wait fixes it (these limits never apply to the MCP calls of an agent you
  approved).

Nothing is queued. A call made while your node cannot be reached is not
delivered later. Once the node is running and connected again, the
connector works without being added again.

## What a connector can save from your chats

Your node receives only what the agent sends in a tool call. That can be:

- something you ask the agent to save;
- a short summary the agent writes when you ask it to.

A connector cannot collect the full conversation, anything said while the
agent calls no tool, attachments, voice, or chats where the connector is
off. Some apps ask you to confirm each write. Your full chat history is
available only through each provider's own export.
