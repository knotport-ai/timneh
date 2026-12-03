# Use organization and group Profiles

Verify the loaded native MCP binding for the person's own node using
[node-selection.md](node-selection.md). Use the agent's binding with shared
access enabled. Follow the person's requested authority, Profile and action.

## Find and use memberships

Call `member_profile_access` with `action: "discover"` and omit `authority`.
Use each returned `next_after_id` as `after_id` to continue. In chat, show the
owner-assigned `name` if present, otherwise the pinned home `address`, and the
confirmed role. Bind selection to the returned `authority` and `home`.
Several groups can share one home. If the name and address leave the choice
ambiguous, show the authority IDs and ask which one the person means. If
`complete` is false, some memberships could not be verified. An unreachable
authority does not establish departure.

Call `member_profile_access` with `authority` set to the verified authority ID
and `action: "list"` to show the Profiles and permissions for that role.
If the list returns `next_after_id`, pass it as `after_id`. Use the chosen Profile UUID as
`profile` with `action: "read"` or `action: "write"`. Use `after_id` to continue
a read when the authority provides `next_after_id`. For a requested write,
send `entry` with `type`, `category` and `text`, plus a fresh UUID as
`request_id`. The authority checks the current role and records the agent's
identity. Report the authority's reply, including any refusal.

## Leave on the person's request

Call `member_profile_access` with `action: "leave"`, the exact `authority`
and a fresh UUID as `request_id`. Report departure only after the authority
replies `state: "left"` and `active: false` for the same authority and request.
Roster revocation and group governance remain operations of their authorities.

## Decide a held write or departure in chat

Leaving always requires one-time approval. A write can also require it.
When MCP holds the call, keep its original arguments and the exact approval ID:

- Held write: `approval_required.id`.
- Held departure: `approval_required.request.id`.

Use the full approval ID for the CLI decision. Keep the original
`request_id` for the MCP retry. Name the destination authority and describe
the exact Profile and entry for a write, or the membership that would end
for a departure. Ask for the person's decision in chat.

On a host with the CLI, verify the same signed-in owner and node as described
in [node-selection.md](node-selection.md). After an explicit yes, run
`timneh approve <id>` with the stored approval ID. After an explicit no, run
`timneh deny <id>` with the same ID. Use a one-time decision. If the person's
answer is unclear or the host cannot verify and run the owner CLI, keep the
request pending and explain what's needed.

After approval, retry the exact original MCP call with the same `request_id`.
After denial, stop. If a reply is interrupted, keep that ID and the original
arguments.

## Use the owner CLI when requested

A host-capable agent can use the verified personal CLI session when the
person requests that route. The CLI result describes the person's access.
The agent's own access is established through its native MCP binding.

- `timneh membership list` checks roles at known authorities.
- `timneh membership profiles AUTHORITY` lists available Profiles.
- `timneh membership read AUTHORITY PROFILE` reads that Profile.
- `timneh membership write AUTHORITY PROFILE --category CATEGORY --text TEXT` writes an entry.
- `timneh membership leave AUTHORITY` requires the person's confirmation.

Use the exact authority address, name or ID and the exact Profile name or
UUID. Reuse the original `--request-id` for a write or departure retry.

## Pair with a new node

Pairing establishes a contact. The authority grants membership separately.
LAN discovery and initial pairing require the CLI on a device on that LAN
with the selected owner's signed-in session. An MCP-only host can present
pairing arrivals through `inbox_summary`. For LAN discovery, sending, or a
recipient's decision, follow [pair-inbox.md](pair-inbox.md) from the device
with that CLI. Verify the full signed peer address and signing root before
sending. The recipient decides whether to accept the pairing request.
