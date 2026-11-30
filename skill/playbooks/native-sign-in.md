# Native owner sign-in

## Open Workbench

When the person asks to open Workbench on the node's own host, run
`timneh node open` for the intended native home, with the same custom
`TIMNEH_NODE_HOME` if set. It asks the running node for a single-use link
over the owner-only control channel and opens the person's browser signed
in. The link expires after two minutes. Never run `timneh node open --print`
yourself and never put a sign-in link in chat or a file: the person runs
`--print` themselves when the host has no desktop session.

If the command reports that no browser could be opened or that the node
issued no link, run `timneh node status` and give the person the reported
loopback Workbench URL with `/sign-in`. The person selects **Continue as
local owner** and the same tab signs in; there is no command to run. The
node allows this only when the browser's connection belongs to the node
owner's account on that host. Otherwise Workbench shows
`timneh node open --print`: the person runs it themselves on the node's
host, with the same custom `TIMNEH_NODE_HOME` if set, and opens the link it
prints. Local owner sign-in requires no email or password and grants no
agent access. If Workbench reports a used or expired link, run
`timneh node open` again. A Windows node offers neither `timneh node open`
nor local owner sign-in yet; use the recovery below.

## Recover with email and password

For recovery, give the person the reported Workbench URL with
`/sign-in?method=password`. The person uses their existing account. If they need the native
setup credentials, give the absolute path to `data/default-account.env`
under the exact native home. The default home is `$HOME/.timneh/node` on
macOS and Linux or `%LOCALAPPDATA%\Timneh\Node` on Windows. The person opens
the file locally and enters `TIMNEH_DEFAULT_EMAIL` and
`TIMNEH_DEFAULT_PASSWORD` in Workbench. Keep both values out of terminal
output and chat.

## Sign in to the CLI

When the person asks for CLI access or requests an agent connection that
needs an owner session, use the supported CLI sign-in below. The local
credential file is read only by the CLI. Sign-in grants no agent access.

1. Run `timneh node status` for the intended home and verify a running
   node and a same-device loopback gateway. Use that exact gateway origin.
   For an explicitly addressed local node, use [node-selection.md](node-selection.md) where the
   resolver is supported, or independently verify the selected home.
   Verify from file metadata that the same home's
   `data/default-account.env` is a regular file owned by the current user,
   with access restricted to that user. Use interactive sign-in if ownership or access cannot be verified. Reject symlinks or a resolved path
   outside that home's data directory. Never use a remote gateway or a
   credentials file from another installation.
2. Run the following once with that release's CLI, without a terminal.
   Keep the original CLI configuration directory for this node, including
   its `TIMNEH_CONFIG_DIR` if isolated. A login makes its session current.
   If another home would be displaced, keep that session current and use an
   authorized isolated configuration for this node. Use the home-change flow
   below only for an explicit device-wide switch.
   Capture the exit status and keep raw output private because it can
   include the account email. Report only the result or a redacted error.
   Only the CLI reads the file. Never open, source, copy or print it.

```sh
timneh login --url <workbench-url> --credentials-file <credentials-file>
```

Verify the resulting session points to the intended node before using it.
If a requested connection reported exit 3, resume it from its preview.
The person still approves the connection and completes its device prompt.
Stop after sign-in if that was the request.

For an explicit home change to this native node, use the credentials file
with the home-change plan so the CLI keeps the new session in memory until
approval. Preview `timneh home set <node> --credentials-file <credentials-file>`
and preserve the normal confirmation when running the approved change.

If file-based sign-in is unavailable or fails, report the specific issue
without exposing credentials. Use interactive sign-in only when needed.
The person enters any password or makes browser decisions themselves.
Use the appropriate interactive flow for remote nodes.
