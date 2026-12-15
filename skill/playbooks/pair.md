# Join or invite someone to a private project

When the person says a colleague invited them, help them join from this
device. If they only say this is their first time with Timneh, establish
whether they have a project invitation or want their own node for personal
use. Use [setup.md](setup.md) for personal setup. Use the person's language.

For a temporary meeting or Zoom room, follow the
[room commands](pair-inbox.md#temporary-meeting-rooms) on existing nodes.
A meeting link never authorizes LAN setup or permanent pairing.

## Check the device

Run `command -v timneh` and `timneh pair --help` before proceeding.
Check the specific subcommand help if its availability is unclear.
For existing nodes use [pair-inbox.md](pair-inbox.md). A session link records
a two-person consent over private IPv4 on a LAN or VPN, even without MCP or
an existing home node. The released node package cannot set up a separate
node for that session; pair the owners' existing nodes instead.
If the CLI is missing or too old, use [setup.md](setup.md) for an authorized
upgrade. Run the commands on the recipient's own device when possible.

## Control LAN discovery

Discovery is on by default in each device's CLI configuration. It
announces the signed identity of the current local home on its local
IPv4 network. When the owner asks if other nodes can discover theirs,
check the current setting:

```sh
timneh discovery status
```

When they ask to stop or resume discovery, run the matching command:

```sh
timneh discovery off
timneh discovery on
```

Check status after the change. Turning discovery off stops announcements
and lookups and saves the choice for future starts. Leave off or on as
the owner chose. Use `timneh discovery list` to look for signed identities
on the same private IPv4 network. Discovery gives no peer trust or data
access. It lists only nodes announcing on this network now. For which
nodes are around or who the owner is paired with, answer from the
contacts list first, as [contacts.md](contacts.md) describes.

## Find my node's pairing fingerprint

When the owner asks for their node's public pairing fingerprint, follow
[node-selection.md](node-selection.md) on the node's device. Confirm local
readiness first. The transport address authenticates a peer for a dial.
For pairing, verify the separate signing root through a trusted channel.
On the intended node, scope the owner-session identity check to its verified
Workbench origin. Verify it belongs to the selected node before sharing:

```sh
timneh pair identity --node <origin> --json
```

The owner can share the public fingerprint through a trusted channel. Keep
session tokens and private keys private.

## Bring in the invitation

### Signed file for an existing node

Use this path when the owner specifically asks to send a signed file or
the recipient has no reachable pairing inbox. Verify the issuer's local
node and obtain the recipient's multiaddress and signing root fingerprint
through a trusted channel. Have the recipient follow the local fingerprint
check above on their own device.

With the owner's authorization, issue a separate file for each chosen
recipient. Select the issuing node explicitly with `--node` when more
than one is configured. Use a private local output path:

```sh
timneh pair issue --recipient <multiaddr> --recipient-fingerprint <verified-root> --comment "Pair our nodes for the release review." --output <invitation-file>
```

The fingerprint pins the recipient's signed identity when looking it up
by address on the LAN.
With discovery off or unavailable, use the independently verified root
directly as the value of `--recipient`. When the issuing node's relay is
on, the file also carries a route to that node through the relay.

Report that the file awaits delivery and the recipient's decision.
Give the owner the file path for private delivery. Convey the issuer's
fingerprint through a trusted channel independent of the invitation
file. Do not send the file, approve on a recipient's behalf, copy it
into context, or create a grant.

When the recipient asks to review a signed file, use their existing node
and the issuer fingerprint they verified independently. Review requires
a compatible CLI. Acceptance also requires that their existing node
supports signed invitation import. If the node needs an upgrade, tell
the recipient what is pending and use their existing node's upgrade path
when authorized.

```sh
timneh pair preview <invitation-file> --issuer-fingerprint <issuer-fingerprint>
```

Present the verified issuer, recipient, purpose and expiry from the
preview. Explain which local node would trust the peer and that any
profile or artifact access needs a separate owner decision. Ask the
recipient to review and approve the exact invitation. Use the review
digest returned by preview to bind acceptance to that file:

Accept only on the recipient's explicit word, after they have compared
the issuer fingerprint with the one received through a trusted channel.
Ask for the contact's name first, as Name the contact in
[pair-inbox.md](pair-inbox.md#name-the-contact) describes:

```sh
timneh pair accept <invitation-file> --issuer-fingerprint <issuer-fingerprint> --review-sha256 <review-sha256> --name <name> --yes
```

`--yes` raises the system's presence prompt on the recipient's device;
only their answer there accepts. For a browser decision, use `--browser`
instead, share the local review URL privately and let the recipient
decide there. Approval on the recipient node pins the issuer there. The issuer's trust of the recipient is a separate step.
If the recipient declines, verification fails, or acceptance cannot be
confirmed, report the current status. Read a modified file only through
a fresh preview, and obtain approval for the newly reviewed invitation.

### LAN session link

For the recipient, ask them to copy the link from the intended
colleague's private message. Run on the same device as that clipboard,
using a fresh private local session directory:

```sh
timneh pair join <session> --clipboard
```

Use `--invite-file` when the invitation already came through a trusted
private file. Never read the link into the conversation, browse or
prefetch it, store it in Timneh, or put it in command arguments or logs.
If the clipboard cannot be used, a hidden prompt is an option when the
person can interact privately with the running command.

For the inviter, establish the project, purpose and requested access.
Preview the exact scope before asking the inviter to create the link:

```sh
timneh pair request --project guide --purpose "Collaborate on the guide" --access inviter-to-recipient:read-profile:Brief
```

Each additional right uses another `--access`. Use
`recipient-to-inviter` for the reverse direction and `deliver-artifact`
for a specific artifact version. Include only requested rights. Omit
access flags to pair with no downstream access. An optional
`--access-until` uses a UTC timestamp. When the inviter asks to create that request, run:

```sh
timneh pair invite <session> --project guide --purpose "Collaborate on the guide" --access inviter-to-recipient:read-profile:Brief
```

Use the confirmed flags or an owner-only `--request-file` containing
the exact preview. Offer the inviter's local page so they can copy and
send the link privately to the intended recipient. Leave the session
available while both decide.

## Review and wait for both people

```sh
timneh pair status <session>
```

Wait until status identifies the peer and current request. For the
recipient, say who invited them, what project and purpose are shown, and
what each person would be allowed to read, send, or receive. Explain
each direction as people and resources, for example, "You could read
Pat's Brief profile. Pat would not get access to any of your profiles."
Name any version and expiry. Pairing records the decision locally.
Profile reads leave the source data at its owner's node. A confirmed
delivery can leave a separate copy with its recipient even after access
expires. There is no automatic sync or data transfer.

Have each owner review and decide in their own browser. Use
`timneh pair open <session>` to open or reopen their local decision
page. Share the local review link printed by the CLI as a clickable link
in that owner's private conversation. It works in the browser on the
paired device after the CLI opens the page. If the opener fails, direct
the owner to open the local session file named review.html and use its
link. Keep that file private and never read it into the conversation.
Keep invitation links, nonces and cookies out of the conversation. Read
status again after the browser action. The invitation, the act of joining,
and the other owner's decision do not constitute approval. If the request
changes, review it again. Report the current next action from status,
including whose decision is pending. Keep checking status when the person
asks you to follow through. End an expired or declined attempt.
Create a fresh invitation only if the owners request another attempt.

## After both decisions

When both decisions are confirmed, report that pairing is complete and
say whether access or delivery remains pending. The released node package
cannot set up a separate node for the session: `timneh pair setup <session>`
says so and names the alternative. If both owners have a node, offer to
pair those nodes with [pair-inbox.md](pair-inbox.md). If an owner has no
node yet, offer personal setup with [setup.md](setup.md) first.

Once the nodes are paired, ask the owner of a profile separately before
applying a matching grant. Ask the sender separately before delivering a
specific version. Use the normal node operation for the reviewed
direction, resource, purpose and expiry. For a profile or single-file
website, follow the instructions in [pair-delivery.md](pair-delivery.md).
Report receipt and acceptance as separate states. If a matching operation
or verification is unavailable, say what is pending. Keep unrelated
profiles, files, keys and conversation history private.
