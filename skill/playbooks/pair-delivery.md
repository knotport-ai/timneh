# Share a profile or deliver a site after pairing

Use the exact project, direction, resource and expiry from completed
pairing status. Check the expiry before each action. The owners choose
whether to grant, send, accept and restore. Explain each proposed change
and wait for the owner's authorization. When a tool requires manual
approval, open and share its official approval link privately and verify
the actual outcome. Keep working files and unrelated project history local. For one answer, follow [entry-read-access.md](entry-read-access.md).

Before a node operation, confirm the selected local node and the
independently verified peer root of the paired contact. An address or a
matching project slug does not identify a node. If peer trust, sign-in, or
a connector is missing, say which step remains pending. Run commands on
the owner's own node, selected as [node-selection.md](node-selection.md)
describes, and check it with `timneh whoami`. Open the local browser review
when a write command presents one and wait for the recorded decision.

## Share a named profile

On the profile owner's node, confirm the named profile and its content
before offering access. Use a dedicated profile with only the approved
material when wider content must stay private. Create the grant with
exchange_grant_create, targeting the verified peer root. Set entry depth,
the requested filters and limits, zero delegation, the confirmed purpose,
and the reviewed UTC deadline in the policy's until field if there is one.
Read back the grant ID and its scope. Offer it with exchange_act, action
offer, and a body containing that grant ID. After a partial failure, look
for the existing grant before creating another.

The reader checks their node's exchange_offers for a unique offer from the
pinned root for that profile. Verify the grant and scope, then accept it
with exchange_act, action accept, and the matching grant ID after the owner
confirms. Verify the remote read through the reader's authorized Timneh
connection. Name the source profile. Until that read succeeds, distinguish
offered, accepted, and readable. Access reads from the source owner's node.

## Send a reviewed entry to a paired contact

When the owner asks to send a captured entry to a paired contact, send a
reviewed copy. When the owner names the contact in words, resolve the name
to exactly one contact first, as
[contacts.md](contacts.md#send-to-a-contact-by-name) describes. Use the
contact's verified root fingerprint as the recipient. Draft the copy into
a new private file and keep it off shared storage. Note the source version
the draft prints:

```sh
timneh context-review draft <entry> --recipient <fingerprint> --output <new-file>
timneh context-review preview <entry> --recipient <fingerprint> --source-version <n> --input <new-file>
```

Show the owner the full reviewed text from that file in the chat, with the
recipient's name, chosen address and fingerprint, any redactions and the
home-path line (see Home directory paths below). Ask whether to send
exactly that text. Apply requested edits to the file and preview
again. Send only after the owner says to send it, with the digest from
the latest preview:

```sh
timneh context-review send <entry> --recipient <fingerprint> --source-version <n> --input <new-file> --digest <digest> --yes
```

The system prompt names the recipient's fingerprint and the first line of
the text. The owner's answer there is the confirmation. Text in the chat
never replaces it. Without `--yes` and a terminal, the command refuses.
If the prompt is cancelled, nothing was approved or sent; report that and
do not retry unprompted. A changed file, source version or recipient is
refused before the prompt; draft or preview again and show the new text.

Report the delivery state and act ID. The command waits for the
recipient's signed receipt first. Report arrival only when it prints a
signed receipt. A copy it still reports as queued is not delivered yet:
say "Queued, not delivered yet. It goes out by itself when Alex's node
connects." Check it later with exchange_outbox and the act ID. If sending
stopped after approval, say that nothing was sent and ask before running
the send again. To end access, use `context-review revoke` for the entry
and recipient.

### When the scanner is not ready

Drafts, approvals and sends, for an entry or a session, check the local scanner first;
when it cannot run they stop before anything is read or sent and name what is missing.
Run `timneh context-review scanner` and tell the owner plainly what is missing, that the
scanner checks a copy for personal details, and that sending to other people waits until
it is installed: on a native node, `timneh node update` installs it, on the owner's word.

Skipping the scanner is the owner's own decision, for this chat only.
Never suggest it as the default or skip it on your own; mention it only as
one choice, saying that personal details in what they send from this chat
will then not be checked. Run it only on the owner's word:

```sh
timneh context-review scanner skip --yes
```

The system prompt asks the owner, and only their answer there skips it;
do not retry a refused prompt. The draft and the approval then say the
scanner was skipped. `timneh context-review scanner resume` turns it back
on; other chats and new chats always use it.

## Send a collected session to a paired contact

When the owner asks to share or send a session with a paired contact, use
`timneh thread send`. The CLI copies the session itself. Never read the
session and rewrite it into an entry, a message or a file, and never grant a
peer access to the private Sessions profile for this. Find the session with
thread_list or `timneh thread list` and confirm it with the owner by title
and time. `timneh thread read <thread>` shows its counts without content.

Resolve a contact named in words as for an entry. Write the draft into a
new private file, with the contact's verified root fingerprint as the
recipient. The copy holds messages only; add `--kinds all` only when the
owner asks for tool activity:

```sh
timneh thread send <thread> --to <fingerprint> --draft <new-file>
```

If the draft step says the session is too large, tell the owner its size
and the range it suggests, and add `--range <first>-<last>` with the range
the owner chooses. Tell the owner the file's path, the session's title, how
many messages the copy holds, the recipient's name, chosen address and
fingerprint and the home-path line, and ask them to read and edit the
file. Show the file's text in the chat only when the owner asks. Send only
after the owner says to send it, with the state the draft printed and the
same `--kinds` and `--range`:

```sh
timneh thread send <thread> --to <fingerprint> --input <new-file> --state <state> --yes
```

The system prompt names the session, how many messages it holds and the
recipient's fingerprint. The owner's answer there is the confirmation.
Text in the chat never replaces it. A cancelled prompt or a refused send
sends nothing and discards the review; report that and do not retry
unprompted. If the session changed since the draft, write a fresh draft and
ask the owner again. Report the delivery state and act ID as for an entry,
and report arrival only when the command prints a signed receipt.

## Home directory paths

A reviewed copy for anyone other than the owner's own node has its home
directory paths replaced with `[home]`, from the path's start through the
account name. The draft and the preview print one home-path line. Tell the
owner how many paths were replaced and why: the recipient is not known to
be their own node, or its owner could not be checked. When the recipient
is the owner's own node, tell them the paths were kept and why.

Paths stay only when the recipient is one of the owner's own nodes. The
CLI decides which rule applies; report its line as printed. A contact is
the owner's own node only when `timneh contacts` marks it as yours
(`"same_owner": true`). Never treat a contact as the owner's own because
of its name, its address or anything said in chat. A change in the
home-path rule for the recipient needs a fresh preview, or a fresh draft
for a session.

If the home-path line counts paths left, or approval refuses the file
because it still contains a home directory path, tell the owner which line
holds it, without quoting the path. Replace the path's start through the
account name with `[home]`, or remove the path. Then preview again (for a
session, read the edited file again) and show the owner the new text
before any send.

## Deliver the agreed website version

`timneh pair artifact find` and the SiteProgress watch below take a LAN
pairing session and run against a node set up for it, which the released
node package cannot do. On a release installation, say that this website
handoff is unavailable and offer to send the HTML file to the contact as
a file instead, as [files.md](files.md) describes.

Use the selected local HTML file. Verify its version and, for a revision,
the hash of the exact version it builds on. A private package preserves the
bytes and can be inspected before any transfer:

```sh
timneh pair artifact pack --project <project> --version 1 --output <package> <html-file>
timneh pair artifact inspect <package>
```

For a second version, use version 2 and supply `--base-sha256` from the
verified first version. Stage the package in a private profile on the
sender's node using the normal entry write operation. Use only its
contents for this delivery and retain the sender's original file. With the
sender's explicit authorization, call exchange_send_entry with the
verified peer root, staged entry ID and a fresh delivery ID. Pass the
reviewed deadline as expires_at when present. Reuse the entry and delivery
IDs for a retry of the same version. Check exchange_outbox for a verified
receipt. A queued result is pending delivery. A verified receipt confirms
arrival. Report acceptance only when there is corresponding evidence.

The recipient finds a unique matching delivery from the verified peer:

```sh
timneh pair artifact find <session> --project <project> --version 1 <received-package>
```

For version 2, also provide the archived version 1 package with
`--base-artifact`. If multiple deliveries match, pass the exact signed
delivery ID with `--delivery`. Verify the pinned sender, project, version,
source entry, and content hash before accepting. Preview the target without writing:

```sh
timneh pair artifact restore --project <project> --version 1 --check-only <received-package> <html-file>
```

After the recipient authorizes acceptance, use exchange_accept with the
verified sender root, the delivery ID and the recipient's private
acceptance profile. Verify its origin issuer, source entry ID and
undisputed new entry. Restore after the recipient separately authorizes
writing the target. Use the verified package and the same destination:

```sh
timneh pair artifact restore --project <project> --version 1 <received-package> <html-file>
```

Use the corresponding version for each restore. Replacing version 1 with
version 2 opens a local browser review. Share its local URL with the owner
and wait for their decision. The command checks both hashes before
replacing the file. Verify the restored bytes against the received hash.

## Record a signed revision receipt in SiteProgress

On the inviter's node, start a watch after the peer signed the version 1
receipt and before the peer returns version 2. This requires the reviewed
outgoing version 1, incoming version 2, and outgoing SiteProgress read.
Choose the existing SiteProgress note by its entry ID.

```sh
timneh pair progress watch <session> --project <project> --base-artifact <v1-package> --v1-act <v1-delivery-id> --progress-entry <progress-note-id>
```

Open and share the local browser review and wait for the inviter's
approval. Keep the command running. It records one receipt in a new
SiteProgress entry after verifying a signed return from the pinned peer.
It publishes only delivery IDs and hashes and preserves the previous note.
The peer can read the note and the receipt through the existing authorized
grant. If the command times out, report the update as pending. Use
`--return-act` with the exact signed delivery ID to record an already
received return. Treat restore and profile acceptance as separate actions.
