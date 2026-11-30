# Adapter Hub

Install individual official adapters on the device that holds the source data. For example, ask your agent, “Find an adapter for Codex session history and install it.” Installation adds an executable. You choose the input and destination profile when you enroll it for collection.

## Install from Workbench

Open **Hub** and choose the device that holds the source data. Click an adapter to see what it reads, what it needs, where its records go and how long they are kept. Click **Install** beside it: the device's running collector picks up the request within seconds, installs just that adapter, and the row shows the outcome. For Linger, choose the apps to read first; only those are enabled when you approve the source. A source build requires Rust and Cargo on the target device. If you prefer to use an agent, ask it to install the adapter by name using the Timneh skill.

Open **Installed** to see the records retained on each device's behalf. Click an adapter row for its last ingest and report time. Use **On / Off** to resume or pause an enrolled source. A new source needs a local collection approval for the input and destination profile.

## Install with the Timneh CLI

On the device where you want to install the adapter, search by name or purpose and use the exact ID from the results:

```text
timneh hub search codex
timneh hub install codex-sessions
```

Timneh installs the executable published in the
`adapters-<full source commit>` release for the commit pinned by the CLI
when one exists for the device, and otherwise builds the adapter from
that pinned source, which needs Rust and Cargo. Installing an adapter does
not enroll a new source.

## Choose an input

| Adapter ID | Source and records |
| --- | --- |
| `codex-sessions` ([source](adapters/codex-sessions)) | Reads rollout files in `sessions` and `archived_sessions`, plus thread names in `session_index.jsonl`, under `~/.codex` by default. Emits threads, messages, and tool activity. |
| `claude-code-sessions` ([source](adapters/claude-code-sessions)) | Reads session and subagent files in `projects` under `~/.claude` by default. Emits threads, messages, and tool activity. |
| `workbuddy-sessions` ([source](adapters/workbuddy-sessions)) | Reads session files in `projects` under `~/.workbuddy-ai` by default. Emits threads with their generated titles, messages, and tool activity. |
| `kimi-sessions` ([source](adapters/kimi-sessions)) | Reads conversation transcripts in `agents` under the Kimi desktop data folder, with each conversation's title and working directory. The default folder, `~/Library/Application Support/kimi-desktop/daimon-share/daimon`, exists on macOS only. Emits threads, messages, and tool activity. |
| `opencode-sessions` ([source](adapters/opencode-sessions)) | Reads `opencode.db` in `$XDG_DATA_HOME/opencode` when that is set, else in `~/.local/share/opencode`, without writing to it. Emits threads, messages, and tool activity. |
| `antigravity-sessions` ([source](adapters/antigravity-sessions)) | Reads `conversation_summaries.db` under `~/.gemini/antigravity` by default, without writing to it. Emits threads and messages; the index holds no tool activity. |
| `jsonl-sessions` ([source](adapters/jsonl-sessions)) | Reads visible text from supported transcripts in `projects/<workspace>/<session>.jsonl`, including supported on-disk session mirrors. Emits threads and messages. |
| `jsonl-local-sessions` ([source](adapters/jsonl-sessions)) | Reads supported on-device transcripts and, in all-history mode, saved notes in `memory` and tasks in `tasks` beneath the selected root. Emits threads, messages, and documents. |
| `sandbox-checkpoints` ([source](adapters/sandbox-checkpoints)) | Reads explicitly saved sandbox progress notes from a checkpoint journal. Emits messages grouped into threads by task. |
| `linger` ([source](adapters/connected-apps)) | Reads the resources named in a local selection file from 19 connected apps, including Gmail, Slack, calendars, files and issue trackers, through each provider's API with local credential files. Emits messages and resource snapshots. |

- **Codex and Claude Code.** Set `folder` to one storage root or `folders` to a JSON array of roots. Use `include_children=false` to leave out child sessions and `exclude_places` to exclude working directories and their descendants. Codex also supports `include_system=true` for automatic reviewer and other internal threads.
- **WorkBuddy and Kimi desktop.** Set `folder` to one data folder or `folders` to a JSON array of folders, and use `exclude_places` to exclude working directories and their descendants. A WorkBuddy folder holds `projects`; a Kimi folder holds `agents` and `runtime`. Outside macOS, Kimi requires `folder` or `folders`.
- **opencode and Antigravity.** Set `folder` to one data folder; these adapters do not take `folders`. Use `include_children=false` to leave out sessions another agent started and `exclude_places` to exclude working directories (Antigravity workspace folders) and their descendants.
- **JSONL sessions.** Set `folder` to the absolute path of the directory containing `projects`. The optional `workspaces` object maps project directory names to `place` (working directory) and `project` (repository address). Set `only_mapped=true` to read only names in that map.
- **On-device app context.** Set an absolute `folder` and choose either `history=all` or `created_after_ms` (a positive Unix timestamp in milliseconds). The latter collects new local chats on filesystems that provide creation times. To avoid duplicate chat collection, use `exclude_workspaces` with a JSON array of workspace directory names or set `include_chats=false` in all-history mode.
- **Sandbox checkpoints.** Set an absolute `folder` to choose the checkpoint directory. By default the adapter uses `timneh/sandbox-checkpoints` under the user's state directory. Save a note by piping selected text to `timneh-adapter-sandbox-checkpoints record`, using the same `--folder` if you chose one during enrollment.
- **Linger.** Set `sources_file` to the absolute path of a private JSON selection file that names each resource and its local credential file. See the [Linger guide](adapters/connected-apps/README.md) for each app's credentials and scope.

The `jsonl-sessions` and `jsonl-local-sessions` adapters can also read WorkBuddy transcripts, under different thread keys. Enroll only one adapter for each folder so sessions are not stored twice.

## Enroll for collection

After installing the adapter, sign in to the destination node with the CLI. For example, to collect Codex sessions on this device:

```text
timneh whoami
timneh collect adapters
timneh collect status
```

If the device has no registered collector, run `timneh collect init`. To enroll the adapter with its default input and private Sessions profile, run:

```text
timneh collect add codex-sessions
timneh collect list
```

Review the input folder and destination before approving. To select a different input, include `--set "folder=PATH"` in the enrollment command. With the ID from the list, run `timneh collect run --source SOURCE_ID --once` for an initial upload if no worker is running. For ongoing collection on macOS, run `timneh collect install` and check `timneh collect status`.

In Workbench, open **Hub**, then **Installed**. Find the device and adapter to see the **On / Off** switch and the number of records currently retained. Refresh after an upload. Switching collection off keeps earlier records. From the CLI, `timneh call adapter_inventory --json` returns the same inventory.

## Build and test the sources

When developing an adapter in a checkout, search the local catalog and test a source installation into a scratch directory's `bin` folder:

```sh
python3 hub/hub.py search codex
python3 hub/hub.py install codex-sessions --root "$(mktemp -d)"
```

Build and test the adapter sources with Cargo:

```sh
cargo build --locked -p codex-sessions -p claude-code-sessions -p workbuddy-sessions \
  -p kimi-sessions -p opencode-sessions -p antigravity-sessions -p jsonl-sessions \
  -p sandbox-checkpoints -p connected-apps
cargo test --locked -p codex-sessions -p claude-code-sessions -p workbuddy-sessions \
  -p kimi-sessions -p opencode-sessions -p antigravity-sessions -p jsonl-sessions \
  -p sandbox-checkpoints -p connected-apps
```

## Stage optional prebuilt executables

Maintainers can run **Stage adapter executables** in GitHub Actions with the
full source commit. It builds and verifies one executable per catalog entry
for each target and uploads them as workflow artifacts. The workflow does
not create tags or releases.

When publication is authorized, review the artifacts and attach the raw
executables to a release tagged `adapters-<full source commit>` at the same
commit. Keep the filenames `timneh-adapter-<id>-<rust-target>`. Installers
use the asset's SHA-256 digest from GitHub for verification.

The targets are `aarch64-apple-darwin`, `x86_64-apple-darwin`,
`x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu`.

## Build Linux executables locally

With Docker, `hub/build-linux-adapters.sh <output-dir> [aarch64|x86_64]`
builds every adapter in a pinned Debian 12 container (glibc 2.36), runs each
one's `describe` command, rejects any executable that needs a newer glibc,
and writes `timneh-adapter-<id>-<rust-target>` files under
`<output-dir>/linux-<arch>/`. It prints each file's SHA-256 digest and
writes no checksum files. Use `--source <dir>` to build a separate checkout.
The `linger` adapter links the system OpenSSL 3 library (`libssl.so.3`), so
the host needs it installed.
