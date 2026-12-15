# Match a request to the CLI

Use the command family that matches the owner's intent. Check the installed command's help for its arguments and available features. Commands with children may also have a default action, such as listing profiles. The device's CLI version and the node's available operations can differ.

| Root command | Subcommands | When to use it |
| --- | --- | --- |
| `login` | — | Sign in to a particular node. Follow the sign-in instructions in [setup.md](../playbooks/setup.md). |
| `logout` | — | End the selected CLI session when the owner asks to sign out. |
| `whoami` | — | Identify the signed-in account and node. A native node's generated internal address is never shown; its transport address or `your node at <gateway>` stands in. |
| `status` | — | Check the node's counts and pending work. |
| `node` | `start`, `status`, `open`, `approve-sign-in`, `stop`, `restart`, `backup`, `check-update`, `update`, `upgrade`, `public`, `connection`, `approve-connection`, `deny-connection` | Manage the local native node. `connection` describes a public access connection by its code and changes nothing; `deny-connection` declines one. `approve-connection` (one `--grant PROFILE:r` or `PROFILE:rw` per profile, `:records` added for its collected sessions) is the owner's own step in a terminal, as Approve on Workbench's Approval page is; never run it, approve a connection by any other route, enter a code anywhere, or pass a code to anyone else. Never run `timneh-node` directly. Follow Public access in [surfaces.md](surfaces.md). |
| `node public` | `on`, `registration-on`, `off`, `status` | Turn public access on with the owner's confirmation in the macOS system prompt (on Linux the owner runs it in a terminal), turn it off, also with the node stopped, or show its state and address. `registration-on` opens only the cloud chat registration endpoint with confirmation in the owner's terminal. Follow Public access in [surfaces.md](surfaces.md). |
| `hub` | `search`, `install` | Find an adapter or install it on this device. |
| `ops` | — | Look up the operation and required arguments on this node. |
| `call` | — | Perform an authorized node operation from its live catalog. |
| `agents` | `mode`, `revoke`, `scan`, `setup`, `auto` | List agents and this device's agent hosts, change the named agent's approval mode, or withdraw its access. `auto` shows or switches automatic connection on macOS and Linux: turn it on only on the owner's word, with `--yes` so the system prompt asks them; turn it off for the device or one host on their word. `scan --dry-run` previews a scan. `setup` is the installer's question for the owner at a terminal; never run it. Follow [setup.md](../playbooks/setup.md#connect-agents-automatically). |
| `requests` | — | List agent requests waiting for an owner decision. |
| `approve` | — | Approve the selected agent request. |
| `deny` | — | Deny the selected request or withdraw an unused approval. |
| `profiles` | `create` | List or create profile boundaries for context. |
| `context-review` | `terms-path`, `draft`, `preview`, `approve`, `send`, `revoke`, `read-preview`, `allow-read`, `read-status`, `stop-read`, `read-offers`, `accept-read`, `viewer`, `scanner` | Preview one-entry access, allow it, check its read receipts or stop future reads. Review one entry for one paired contact and send it on the owner's word. Report the home-path line with the recipient's name (or chosen address) and fingerprint start. Follow [pair-delivery.md](../playbooks/pair-delivery.md). |
| `context-review viewer` | `read`, `status`, `open`, `model`, `forward`, `export`, `reports`, `report` | Use one sealed answer under the accepted rules. Inspect local disclosures and submit a selected incident to the source. |
| `context-review scanner` | `skip`, `resume` | Show whether the local scanner can run and what is missing. Skipping it is the owner's own decision for the current agent chat only: run `skip --yes` only on their word, so the system prompt asks them; never suggest it by default. `resume` turns it back on. Follow [pair-delivery.md](../playbooks/pair-delivery.md). |
| `thread` | `list`, `read`, `send` | Find collected sessions, show one's counts without content, or send a reviewed copy of one on the owner's word, with the home-path line its draft prints. Follow [pair-delivery.md](../playbooks/pair-delivery.md). |
| `connect` | — | Connect a supported client using its own agent credential. |
| `disconnect` | — | Remove the selected client's connection and revoke its local agent. |
| `collect` | `init`, `add`, `local-chats`, `linger`, `private-sessions`, `adapters`, `list`, `remove`, `rewind`, `recover`, `status`, `run`, `install`, `uninstall`, `start`, `stop` | Register sources, check coverage and uploads, or manage background collection. Follow [collecting.md](../playbooks/collecting.md) before changing a source. |
| `collect linger` | `status`, `setup` | Report each app's Hub membership and setup state. Use `setup --app APP` to set up one app and add it in the Hub if needed. Get device approval before collecting it. Follow [linger.md](../playbooks/linger.md). |
| `environment` | `return`, `enroll-account-session-export`, `import-session`, `import-codex-session`, `register-codex-cloud-session` | Enroll a selected session source or a separate account-wide export source, import a provider session, or read a selected thread from the installed Codex App Server. Follow [Cloud sessions](../playbooks/cloud-sessions.md) for Codex Cloud collection. |
| `inbox` | — | List what arrived from other nodes, one line each, without content. Open, accept or decline an item only on the owner's word. |
| `notice` | `register-host`, `hook` | Integrate the local host with session notifications. These commands run in the host's hook context. |
| `secret` | `set`, `list`, `remove`, `copy`, `handoff` | Manage secrets through the protected flows in [secrets.md](../playbooks/secrets.md). |
| `secret handoff` | `card`, `send`, `receive` | Give one secret to one paired person, only when the owner selects the secret, its scope and version and the person. Both owners make a public device card with `card` and verify each other's full device key ID. `send` asks in the system prompt and writes a sealed file the owner transfers to that person; `receive` takes the verified sender and a new local secret name. Keep the value out of the chat, the clipboard and the context tools. |
| `run` | — | Supply a named secret to an authorized command as described in [secrets.md](../playbooks/secrets.md). |
| `device` | `show`, `list`, `remove`, `trust-builds`, `prompts` | Inspect existing registrations with list. Show registers this device on first use. |
| `device prompts` | `on`, `off`, `status` | Control automatic opening of approval pages on this device. |
| `home` | `show`, `resolve`, `set` | Inspect the current routes, verify a node locally or dial its multiaddress on the LAN as in [node-selection.md](../playbooks/node-selection.md), or preview a device-wide switch. |
| `identity` | `verify`, `verify-log`, `verify-receipt`, `verify-delivery` | Verify signed descriptions, identity history, receipts or task-delivery evidence from supplied files. |
| `task` | `save`, `resume`, `export`, `delivery-status`, `review-facts` | Save, resume or export a checkpoint, or review quotes offline. Follow [tasks.md](../playbooks/tasks.md). |
| `pair` | `identity`, `send`, `meeting`, `inbox`, `sent`, `approve`, `decline`, `review`, `issue`, `preview`, `accept`, `request`, `invite`, `join`, `status`, `decide`, `open`, `setup`, `link`, `artifact`, `progress`, `node` | Use [pair-inbox.md](../playbooks/pair-inbox.md) for existing nodes and temporary meeting rooms, and [pair.md](../playbooks/pair.md) for a scoped invitation. Approve or decline only on the owner's word, with `--yes` so the system prompt asks them; give the owner the review URL when they prefer a browser decision. Ask for the contact's name and pass it with `--name` to `send`, `approve` and `accept`. `setup`, `link`, `node`, `artifact find` and `progress` need a node set up for a LAN session, which the released node package cannot set up. |
| `pair meeting` | `sender`, `create`, `join`, `reconnect`, `send`, `listen`, `read`, `revoke`, `close` | Start, join, reconnect to, read, send in, listen in, revoke or close a temporary host-forwarded meeting room. Follow [pair-inbox.md](../playbooks/pair-inbox.md). |
| `pair artifact` | `pack`, `inspect`, `find`, `restore` | Package and receive a selected artifact under the scope in [pair-delivery.md](../playbooks/pair-delivery.md). |
| `pair progress` | `watch` | Update project progress when the agreed revision receipt has been verified. |
| `contacts` | `name` | List paired contacts by name with what the node knows: on this network, last contact and items waiting. Name or rename one on the owner's word. Answer which nodes are around from it first. Follow [contacts.md](../playbooks/contacts.md). |
| `membership` | `list`, `profiles`, `read`, `write`, `leave` | Check current organization and group roles, use a named Profile through your person node, or confirm departure with the authority. |
| `discovery` | `on`, `off`, `status`, `list`, `start`, `restart` | Find signed identities announcing on this LAN now, or control the local discovery worker. A contact missing from its list is still a contact. |
| `peer` | `send`, `broadcast`, `broadcast-status` | Deliver a message or check each selected broadcast recipient's receipt. A recipient may be a contact's exact name or fingerprint start. Follow [messages.md](../playbooks/messages.md). |
| `file` | `send`, `list`, `show`, `accept`, `decline`, `withdraw`, `export`, `remove` | Offer one file to a paired contact, follow a transfer, or accept, decline, withdraw, export or remove one on the owner's word. `send`, `accept`, `decline` and `remove` take `--yes` so the system prompt asks the owner. Follow [files.md](../playbooks/files.md). |

## Offer the next useful step

After reporting the observed result, ask one short question when another decision would move the owner's task forward. Use the actual state, recipients and scope. Finish any steps already authorized. Honor a request to stop at a milestone.

- A home is selected but the collector points elsewhere: “Your editor and collector use different nodes. Would you like to see what switching them would change?”
- Outside onboarding, a client can read context but its chat source is missing: “You can read project context here. Would you like to check whether this client's chats can also be collected?”
- A mutual pairing is confirmed: “You and Alex are contacts. Would you like to send Alex a test message?”
- A broadcast has mixed results: “Alex's node returned a receipt. Robin's copy is queued, not delivered yet; it goes out by itself when Robin's node connects. Would you like to see what your contacts list knows about Robin?”
- A user requests a status check and everything is complete: report the result. A follow-up question is optional.

## Check a person's context coverage

Identify the personal node by its full address and verified identity. Keep test homes separate. Agents on several devices can read the same permitted entries and records when they select the same personal node. Each device that contributes history needs an enabled collector or a supported host integration.

Check the actual home, the current client's endpoint and permissions, each registered source and its last successful upload. A running collector and an empty queue alone cannot establish that a particular host's chats are indexed. An MCP connection can read and write entries even when its host has no transcript adapter. Report history coverage per source. For a continuity test, use a synthetic entry and a separate synthetic chat turn; verify each from a fresh session of the second client.
