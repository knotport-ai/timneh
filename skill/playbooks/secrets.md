# Secrets

Read this when the person asks to store, use, list, remove or share a
secret: a password, key, token or other value that commands should use
without anyone pasting it again. The value lives in this machine's keychain;
the node holds the name, never the value. This works on macOS only.

## No tool here

Before any secret operation, run `command -v timneh`. If it finds nothing,
the `timneh` program is not here (a chat surface, or a maker's cloud sandbox
that has not joined as a place), and a secret cannot be stored or used
here. Say that in one sentence. Never ask for the value, never offer to take
it in the conversation or to put it in a command, and say where it can be
done: on the person's own device, by their agent there, or in a sandbox
that has joined as a place ([places.md](places.md)).

## Rules

- A value never passes through you. Never ask for it in the conversation,
  never read the clipboard, and never put a value in an argument, a file, an
  entry or a message. If the person pastes one into the conversation
  anyway, do not repeat or store it: tell them it is now in this
  conversation, and suggest replacing it at its source and storing the new
  one from the clipboard.
- Storing, using, removing, copying, granting and keeping a value each show
  a system prompt on the person's machine (fingerprint, watch or password)
  that names the action and the secret, with no `--yes` needed, such as "store DEPLOY_TOKEN" or "use
  DEPLOY_TOKEN for psql". Tell the person before you run the command that
  the prompt will appear and what it will name.
- Exit 4 means the person did not confirm: the prompt was refused,
  cancelled, unanswered or could not be shown (a remote shell, no one at
  the screen), and nothing was read, changed or run. Tell the person; never
  run it again unless they ask.

## Storing

1. Agree on the name with the person: upper-case letters, digits and
   underscores, starting with a letter, such as `DEPLOY_TOKEN`.
2. Ask the person to copy the value to the clipboard and tell you when it
   is there.
3. Run `timneh secret set NAME --clipboard`, adding
   `--description <text>` with what it is for (never the value),
   `--scope <repository>` when it belongs to one repository, and
   `--expires <when>` (`2027-01-31`, `90d`) when they gave an end. The
   clipboard is cleared afterwards. Setting a name again replaces the value.
4. Tell the person in one line: stored as the name, in this machine's
   keychain, with only the name at the node.

## Using

Run `timneh run --secret NAME -- <command>`. Add `--secret VAR=NAME` to put
it in another variable, `--scope <repository>` for a scoped secret, and
repeat `--secret` for several. The value reaches the command in its
environment only, and its output shows `[secret:NAME]` where the value
would be. Write the command so the program reads the variable itself; never
put the value in an argument (`sh -c 'tool "$TOKEN"'` shows it to every
process on the machine). A use is recorded at the node.

## Listing and removing

- `timneh secret list` shows each secret's name, scope, whether this
  machine holds the value, its last use and expiry. It shows no prompt.
- Remove only when the person asks: `timneh secret remove NAME`. It is
  removed at the node and from this machine; other machines that hold the
  value keep it until it is removed there.

## When the person asks for the value

You cannot read a value out, and no command prints one; say so plainly. If
they want it for themselves, for example to paste into a sign-in page,
offer `timneh secret copy NAME`: after the prompt the value is on their
clipboard for 30 seconds (`--seconds`, at most 300), hidden from clipboard
history, then cleared. Run it only when they ask for the value for
themselves, never to use it yourself, and never read the clipboard.

## Sharing with an environment

A place of an environment (a sandbox or a machine that joined) uses a secret
only once it is granted. Ask first, naming the secret and the environment;
a place keeps what it already took even after a grant is taken away.

- `timneh secret grant NAME --to <environment>`, with `--until <when>` (at
  most 366 days) when the person gives an end. The environment's definition
  must list the name. Places then use it with `timneh run --secret NAME -- <command>`.
- `timneh secret keep NAME --in node` keeps the value sealed in the node, so
  places get it even when this machine is off; the node cannot open it.
  `timneh secret keep NAME --in device` takes it back out.
- `timneh secret grants` lists the grants;
  `timneh secret ungrant NAME --from <environment>` takes one away.
