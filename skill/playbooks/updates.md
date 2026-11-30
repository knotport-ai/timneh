# Update a native installation

Verify the live binding for the selected installation using `node-selection.md`.
Use the Timneh connector for that installation. If the target is ambiguous
for an explicit request, ask which installation the owner means.

## Daily check

When handling the first user request in a conversation, call `node_update_check(action)`
with `action` set to `daily` if the verified connector offers it. Continue
the owner's request even when the check is unavailable. On a chat spanning
more than one day, call it again on the first request of the new local day.
If you cannot tell whether the day has changed, let the installation decide
by calling `daily` on that request. The installation shares the daily check
and notice across chats and agents.
If the request itself is to check or install an update, use that explicit flow.

For `available`, tell the owner the `installed_version` and
`available_version` and offer to update. For `current`, `skipped`,
`unavailable`, a tool error, or an unsupported connector, continue quietly.
A daily check is read-only.

## Check on request

For a request such as "Check for Timneh updates", call `node_update_check(action)`
with `action` set to `check`, even after a daily check. Report both
versions if an update is available, the installed version if it is current,
or the reason the check could not finish. Checking never installs an update.

## Install on request

For a request such as "Update Timneh", call `node_update(action, operation_id)`
with `action` set to `apply` and a fresh lowercase version 4 UUID for
`operation_id`. Keep that ID. If the response is pending, call
`node_update_check(action, operation_id)` with `action` set to `verify`
and the original ID. If the connector drops, let it reconnect to the same
installation, reverify the binding and use `verify` with the original ID. Do not submit another apply to
find out what happened. While the update is pending, check again after a
short wait. Report the verified active version from a successful result,
the reason for a failure, or that the result could not be verified.

If the tool is absent or refuses access, explain why. The owner can check
from the verified native installation's device with
`timneh node check-update --json` or apply with `timneh node update`.
On an authorized CLI surface, use those commands only after verifying that
the CLI targets the same local installation the owner selected. Do not use
local commands to work around a refusal by the selected MCP binding.
After a CLI update, run `timneh node status --json` for the same installation.
Report the active `version` only when `state` is `running` and the version
matches the result from the updater. Report a failure if the update fails
or the expected release is not running.
