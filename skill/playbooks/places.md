# Places and environments

Read this when the person asks to define, show, render, bring up or take
down an environment, to list, approve or remove places (the sandboxes and
machines that joined their node, also called execution nodes), to choose
where work should run, to open a terminal or a port on one, to run
something in one, or for a machine at a cloud provider. Run
`command -v timneh` first: if it finds nothing, say in one sentence that
places cannot be managed here, only by the person's agent on their own
device or in a place that has joined.

Not in the first release: bringing up a sandbox or a machine at a cloud
provider, and joining a private network. Do not offer either, and do not
follow the sections "Bringing a sandbox up", "A machine at a cloud
provider" and "Joining the person's own network" below. If the person asks
for one, say it is planned and not available yet.

## How the person confirms

- `environment up`, `environment down` and `place remove`: run them first
  without `--yes`. Each shows its plan, or names the change, and stops
  (exit 2) with nothing changed. Show the person that in full and ask.
  After a clear yes, tell them a system prompt (fingerprint, watch or
  password) will appear naming that change, and run the same command with
  `--yes`. For `place end-key`, `--remove-places` stands for `--yes`.
- Making a joining key, approving a place, and opening a terminal, a
  command or a forward in a place show that prompt on their own, such as
  "approve the place 3f2a-... for the environment web" or "run `df -h` on
  the place 3f2a-...". Tell the person before you run the command that it
  will appear. Every opening is confirmed; there is no standing approval.
- Exit 4 means the person did not confirm (refused, cancelled or unanswered)
  and nothing changed. Tell them; never run it again unless they ask.

## Defining and showing

- `timneh environment list` and `timneh environment show <name>` show what
  exists. The MCP tools `environment_list` and `environment_get` read the
  same.
- To define one, write its document (a TOML file: name, kind, description,
  repositories, setup, variables, the names of its secrets, size) and run
  `timneh environment set <file>`; the node's refusal says what to fix.
  From a development container file:
  `timneh environment import <file> --name <name>`. Secrets are named,
  never given a value. To change one, `timneh environment show <name> --file`
  prints the document: save it with your file tool, edit it, set it again.
- Remove one only when the person asks: `timneh environment remove <name>`.

## Rendering

`timneh environment render <name> --for <target>` writes it out for a
tool's cloud form (`--for claude-code-cloud`, `--for codex-cloud`) or a
development container file (`--for devcontainer`, with `--output <file>`). For a value the
person pastes into a form, `--field <key> --copy` puts it on their
clipboard instead of your output. If it refuses over a secret it cannot
attach, ask the person: `--lower NAME` makes it a variable that code in the
place can read, `--leave-out NAME` leaves it out.

## Bringing a sandbox up

1. Run `timneh environment up <name>`. It shows the plan (what it creates,
   the steps, what it cannot honour, the cost per hour) and stops.
2. Show the person the plan and the cost per hour, and ask.
3. On a clear yes, say that one system prompt will name what is created,
   its cost per hour and its joining key, and run
   `timneh environment up <name> --yes`. It waits for the instance to join
   (up to 15 minutes) and approves it; the key is never shown.
4. Tell the person which place joined, that it costs until it is taken
   down, and the command that takes it down.

If it stops over a secret it cannot attach, ask about `--lower` and
`--leave-out` as in Rendering, then show the new plan before going on.

## A machine at a cloud provider

When the person asks for one ("open me a devbox on Google Cloud"), do every
step yourself; they only answer and confirm.

1. Check the provider's program: `command -v timneh-provider-gcloud-vm` for
   Google Cloud (`environment up` names it too). If it is missing, tell the
   person and stop: never another provider, never the cloud tool directly.
2. Read, and only read, `gcloud config configurations list` and
   `gcloud projects list --configuration <name>`. Ask which configuration,
   project, zone and size; never guess or take the active one by default.
3. Write a definition from their sentence (kind `sandbox`, its `size`, and
   `lifetime.max_hours` so a forgotten machine stops costing), store it with
   `timneh environment set <file>`, and bind it:
   `timneh environment bind <name> --for provider --provider gcloud-vm --set configuration=<configuration> --set project=<project> --set zone=<zone>`.
4. Before anything is made, say what will be created, where (configuration,
   project, zone), its cost per hour and when it ends; then bring it up (above).
5. Then: "open a terminal on it" or "run a command on it" as in Reaching a
   place; "which machines do I have": [machines.md](machines.md); "remove it":
   `timneh environment down <name>`.

If `environment up` refuses because the person's data is kept on a node
only this machine can reach, say the machine could not reach it and offer
`timneh home` ([setup.md](setup.md)); where their data is kept is their choice.

## Status and taking down

- `timneh environment status` lists live instances and their places.
- Only when the person asks: `timneh environment down <name>` (or the
  instance's id), confirmed as above with `--yes`.

## Removing something by name

When the person says "remove <name>", find out what it is first:

- If `timneh environment status` lists a live instance with that name or
  id, or whose place it is, it is a sandbox made by `environment up`:
  `timneh environment down <name>` removes its place, then the instance,
  which ends its cost; `place remove` alone would leave it costing.
- Otherwise, if `timneh place list` shows it (by environment, id or
  fingerprint), it is a machine that joined with a key:
  `timneh place remove <place>`, with the place's id or fingerprint. The
  machine keeps running; only its access to the node ends.
- The definition itself: `timneh environment remove <name>` takes nothing down.
- If more than one fits, or nothing does, ask which they mean.

## Choosing where to run

Each place reports what it has: processors, memory, free disk,
accelerators, system and architecture. These figures are the place's own
word; say so when you use them.

- When a task needs more than where you run (many processors, much memory,
  an accelerator, another system or architecture), call
  `environment_list` with `needs`, in the form of an environment's `size`:
  `cpus`, `memory_gb`, `disk_gb`, `arch`, `os`,
  `accelerators: {count, kind, memory_gb}`. Or run
  `timneh place list --needs cpus=8,memory_gb=32,accelerators=1 --json`, or
  `timneh place list --fits <environment> --json` for an environment's own
  size.
- Each place comes back `meets`, `short` (each field it falls short in,
  with what was asked and reported) or `unknown` (a field was not
  reported). The first that meets is the smallest that is enough.
- Tell the person which place you would use and why. Nothing is started
  there because it meets a need; working there is the person's choice.
- `timneh environment status <name>` shows an environment's places against
  its size.

## Reaching a place

The person can have a terminal, a port or a command in a place in two ways,
set by the environment's `shell`:

- `via network`: the place joins a private network the person already
  uses, and their own `ssh` reaches it there.
- `via node`: SSH runs from the person's device to the place inside a
  connection the node carries and cannot read. The place needs nothing but
  outgoing HTTPS.

The same commands serve both:

- "Open a terminal on that machine": run
  `timneh place shell <place> --open --json`. A window of the person's
  terminal opens, and they confirm the prompt there. You never see that
  terminal; do not try to type into it. If the answer says no window could
  be opened, give the person the one line it printed.
- "Give me its port 8080": run
  `timneh place forward <place> 8080:8080 --background --json` and give the
  person the local address. `timneh place forward --list` shows the
  forwards this device started; `timneh place forward <place> --stop` ends
  them. Through the node a forward also ends after
  30 minutes without traffic or after 12 hours.
- One command there, for the person or for your own work: run
  `timneh place exec <place> --json -- <command>`. Quote what the remote
  shell must keep together. Output comes back with the person's secret
  values taken out; still never repeat anything that looks like a secret.
  Run only what the request needs, and never keep a session for later.
- `--print` shows the command without running it; it holds no key.
- Find `<place>` with `timneh place list --json` or `environment_get`.

What the answers mean:

- Exit 4, or an outcome `not_confirmed` or `no_prompt`: the person did not
  confirm and nothing ran. Tell them; never run it again unless they ask.
- `not_verified`: the place's report or identity did not check out. Do not
  use that place; tell the person.
- `not_approved_here` or `key_refused`: only the device that approved the
  place can open it; ask the person to do it there.
- Forwarding reaches only ports on the place's own loopback.
- `host_key_refused`: something answered in the place's stead. Stop and
  tell the person; do not try again.
- `not_listening` or `not_accepted`: `timneh place run` is not running in
  the place.
- `limit`: four sessions are already open to that place.
- `no_shell`: its environment has no `shell`. Offer to set one up.
- Follow `next_step` when one is given.

Never improvise a way in: no SSH address you found yourself, no provider
console, no credential taken from the place or the node, and never run
`ssh` to a place yourself around these commands.

### Joining the person's own network

When the person asks to let a sandbox join a private network they already
use:

1. Set `shell` in the environment's document and set it again with
   `timneh environment set <file>`:
   `via = "network"`, `name` (the name the place gets there; `{place}` is
   replaced by the first group of its fingerprint), `user` if needed,
   `join_secret` (a secret's name, also listed in `secrets` with use
   `variable`), and `up`, the network program's own join command, which
   reads the key from the variable of that name and the place's name from
   `TIMNEH_SHELL_NAME`. Its `setup` installs that program.
2. Ask the person to copy the network's joining key on that network's own
   page. Then run `timneh secret set <NAME> --clipboard` and
   `timneh secret grant <NAME> --to <environment>`; each shows a system
   prompt. Never ask for the key in the conversation.
3. The place joins the network by itself and reports its name and host
   keys; `timneh place list --json` shows it under `shell`.

### When the place cannot be reached

If one of the person's agents runs in that place, you may instead send it
the work with `message_send(to, text, kind)`. Use the intended agent's id
from `messages.recipients` and set `kind` to `task`. It reads the message
at the start of its next task, since an idle agent is not woken. An agent that
itself runs in a place cannot open a window on the person's device: say so,
and offer to send the request to an agent on a device.

## Places

- `timneh place list` shows each place's environment, state and
  fingerprint, with alarms first. Tell the person about any alarm, such as
  a joining key used twice.
- To approve a waiting place, ask the person to compare the fingerprint
  `place list` shows with the one the place shows, then run
  `timneh place approve <place>`, adding `--adapter codex-sessions` and
  `--adapter claude-code-sessions` when its sessions should come back.
- Remove one only when the person asks: `timneh place remove <place>`,
  confirmed as above with `--yes`. Its credential stops working at once.
- For a joining key that may have leaked: `timneh place end-key <key>`
  ends it and lists the places that joined with it. Add `--remove-places`
  only when the person says to remove them; a system prompt names them.

## Joining keys

A joining key lets one place join the node. Never let one into your output,
a file, an entry or a message.

- For a sandbox, `environment up` makes and passes the key itself.
- For a machine the person sets up themselves, run
  `timneh place key --environment <name> --start-text --copy --seconds 300 --approve`.
  Add `--platform <platform>`, such as `--platform linux-x86_64`, when that
  machine is not like this one. After the prompt, the line that installs
  the tool and joins is on the person's clipboard, hidden from clipboard
  history; they paste it into the machine's terminal. The command waits
  (by default 10 minutes, the key's life) and approves the place when it
  joins.
- When the key must reach a script instead, use `--output <file>`: a new
  file only the person can read. Never read that file into your output.
- Never run `timneh place key` without `--copy` or `--output`; the tool
  refuses to print a key to you anyway. `timneh call` hides keys in its
  answers; do not try to get one another way.
