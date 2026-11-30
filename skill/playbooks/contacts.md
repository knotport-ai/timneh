# Contacts and nodes nearby

A contact is a node the owner has paired with. The owner's node keeps each
contact, with the name the owner gave it. LAN discovery is separate: it
lists only nodes that announced themselves on this network in the last
minute. A contact whose node is asleep, off, on another network or has
discovery off is missing from discovery and is still a contact.

## Which nodes are around

When the owner asks which nodes are around, which nodes are on their
network, who they are paired with, or whether a contact is online, list
the contacts first:

```sh
timneh contacts --json
```

Answer by name. A contact with no name is shown by the address its owner
chose. A node with only the internal address it generated for itself
(`<name>@node-<hex>.localhost`; `-` in the Address column) is shown as
`contact` and the first 8 characters of its fingerprint, such as
`contact AbCd1234`. Never read out a generated address, even from
`--json`. For each contact, give only what the node knows:

- Network: "On this network now" when discovery on this device heard its
  fingerprint (`"on_network": true`), otherwise "Not on this network".
  When discovery is off on this device (`"discovery": "off"`), say "LAN
  discovery is off on this device, so I can't say who is on this network."
  When discovery could not look (`"discovery": "unavailable"`), say that
  you can't say who is on this network, and why.
- Last contact: the time of the newest signed receipt from it or arrival
  from it. With none, say "No contact since pairing on" and the pairing
  date, or "No contact since pairing" when the date is unknown.
- Waiting: how many items wait for delivery to it and how long the oldest
  has waited, or "Nothing waiting".

A contact marked `"same_owner": true` (yours in the Kind column) is one of
the owner's own nodes. Only `timneh peer send` to that node, with both
nodes signed in on this device, marks a contact so; nothing else does.
With no contacts, the command says "No paired contacts yet."; say so.

Then report discovery as a separate part:

```sh
timneh discovery list --json
```

Say what discovery sees on this network now: this device's own node,
contacts by their names, and any other node by its address and the start
of its fingerprint. Never merge the two parts into one list.

Examples with one contact named Alex:

> You have one contact: Alex. On this network now. Last contact today 14:02. Nothing waiting.
> Discovery also sees this Mac's own node and no others.

> You have one contact: Alex. Not on this network. Last contact today 14:02. Nothing waiting. The pairing is intact.
> I can't tell whether Alex's node is running right now; sending something is the only way to find out.

> You have one contact: Alex. Not on this network. Last contact today 10:42. 1 item waiting for delivery, for 3 hours. The pairing is intact; it will go out by itself when Alex's node connects.

For an unnamed contact, offer once to name it, as Name a contact below
describes.

## What the node cannot know

- Never say that a contact is offline or unreachable, or that a pairing
  broke, because the contact is missing from discovery. Say "not on this
  network" and that the pairing is intact.
- The node cannot tell whether a contact's node is running. Sending
  something is the only way to find out. Say so when the owner asks
  whether a contact can be reached.
- Never dial, resolve or send anything only to check a contact. Send only
  what the owner asks you to send.
- The contacts list is for the owner and the owner's own agents. Never
  copy it into an entry, a message or a copy for another node.
- A contact's name stays on the owner's node. It is never sent to the
  contact.

If this installation has no `timneh contacts`, or the CLI says the node
needs an update, say that this version cannot list contacts. Report discovery, and say that contacts away from
this network do not appear there. Offer the compatible upgrade in
[setup.md](setup.md).

## Name a contact

When the owner asks to name or rename a contact, or accepts your offer for
an unnamed one, ask "What do you want to call this contact?" and suggest
the name part of an address its owner chose, never of a generated one. Run
on the owner's word:

```sh
timneh contacts name <contact> <name>
timneh contacts name <contact> --clear
```

`<contact>` is the contact's current name, address, fingerprint or
fingerprint start as the list shows it (`contact AbCd1234`). A name
has at most 64 characters and no `@`, `/` or control characters. Names
that differ only in case, spacing or full-width forms count as the same
name.

A name already in use is refused, and the message names the contact that
holds it. Relay that plainly and ask for another name. Rename the other
contact only on the owner's word.

A contact who installs Timneh again gets a new identity and appears as a
new contact. The old contact cannot be removed yet. Renaming the old
contact frees its name.

## Send to a contact by name

Before anything is sent to a contact the owner names in words (a message,
a broadcast, an entry, a session copy or a file), run `timneh contacts --json`.
Find exactly one contact whose name matches. Case, spacing and full-width
forms are ignored; nothing else is. Never pick a partial or similar name,
and never a row from discovery.

- One match: show its name, the address its owner chose (never a
  generated one) and the first 8 characters of its fingerprint in the
  confirmation, for example "Send to Alex (alex@node.example.test,
  fingerprint WxYz5678)?" or "Send to Alex (fingerprint AbCd1234)?"
- No match: send nothing. List the contacts by name and ask which one the
  owner means.

The CLI resolves a recipient's name the same way. For an unknown name it
exits with a usage error that lists the contact names and sends nothing.
An unnamed contact the owner picks from the list is passed as
`contact AbCd1234`: with no contact of that name, the CLI takes the one
contact whose fingerprint starts so, and refuses a start several share.

## Waiting and delivered items

`timneh peer send`, `timneh peer broadcast` and `timneh context-review
send` wait a few seconds for the contact's signed receipt before they
answer. When the command reports the item as delivered (`"state":
"sent"` with a receipt), say: "Delivered to Alex, with a signed receipt."
Only when the command still reports it as queued after that wait, say:
"Queued, not delivered yet. It goes out by itself when Alex's node
connects." When it also shows the attempts and why the last one did not go
through (`attempts` and `reason` in JSON), relay both as given: "Tried 3
times so far; last attempt: contact not reachable." Never report a queued
item as delivered or as failed, and
never send again only to find out. A waiting item cannot be withdrawn
yet. A file offer can be withdrawn; its states are in
[files.md](files.md#progress-and-waiting).

When `inbox_summary` lists a `delivery` item, tell the owner once, for
example: "Your message to Alex from 10:50 was delivered at 14:02, with a
signed receipt." A delivery needs no decision. Only a message or reviewed
copy delivered more than 60 seconds after it was sent gets such a line.
