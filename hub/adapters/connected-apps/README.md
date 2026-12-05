# Linger

Linger uses each provider's HTTPS API directly. It runs on the collector
device and uploads records to the Timneh profile you choose.

Install it from Workbench's **Hub** or with `timneh hub install linger`
on the collector device. It needs no system TLS library or certificate
store. To build from a checkout of this repository:

```sh
cargo build --locked --release -p connected-apps --bin timneh-adapter-linger
```

Keep the credential files and selection file in a private directory on
the collector device. The source settings store the selection file path.
Linger reads the credentials locally.

## Set up with your agent

After installing Linger, ask your agent on the collector device, for
example: “Set up Linger for Gmail.” The agent first reports what each chosen
app still needs, then takes you through the missing steps. The same steps
run from a terminal:

```sh
timneh collect linger status
timneh collect linger setup --app gmail --gmail-label INBOX
timneh collect linger setup --google-client /path/to/private/gmail-client.json
timneh collect linger setup --profile Mail --yes
```

`status` names, for each app, whether its resources are chosen and whether
each credential file is present and usable, whether collection is approved
and into which profile, and the last run with its records. With `--verify`
it also asks Google whether each saved Google sign-in still works; no mail is
read. `setup` writes the selection file, signs in to Google for Gmail in your
browser with your own OAuth client, saves the authorized-user credential in
the collector's private folder (`collector/linger/` in the CLI configuration
directory, each file readable by you only), and approves the source with the
device's confirmation. It continues where an earlier run stopped. The Hub in
Workbench shows the same state for each device. Apps other than Gmail keep
the manual steps below.

Linger answers the adapter `ready` call with this report. It reads the
selection and the shape of each credential file and returns states and
resource names only, never resource IDs, paths or credential values.

## Supported apps

Each entry in the selection reads one resource.

| App | Data available as context |
| --- | --- |
| [Gmail](#gmail) | One label. Plain-text messages and selected headers, with snippets as a fallback. Attachments stay in Gmail. |
| [Slack](#slack) | One channel. Top-level messages and broadcast replies. |
| [Outlook Mail](productivity.md#outlook) | One message. Subject, plain-text body or preview, sender, timestamp, and attachment indicator. |
| [Outlook Calendar](productivity.md#outlook) | One event. Subject, preview, times, location, organizer, and event status fields. |
| [Google Calendar](productivity.md#google-workspace) | One event. Title, plain description, status, location, and times or all-day dates. |
| [Google Drive](productivity.md#google-workspace) | One file. Name, file type, modification time and trash status, plus a downloadable Google Doc's plain text or the file description. |
| [Google Meet](productivity.md#google-workspace) | One conference record. Start, end, expiration, and space identifier. Participants, recordings, and transcripts stay in Meet. |
| [Calendly](productivity.md#calendly) | One scheduled event. Name, times, status, and location type. |
| [Canva](productivity.md#canva) | One design. Title, creation and modification times, and page count when available. |
| [GitHub](work.md#selected-work-resources) | One issue or pull request. Title, description, and state. |
| [Notion](work.md#selected-work-resources) | One page as Markdown. Inaccessible or truncated content can produce a partial snapshot. |
| [Discord](work.md#selected-work-resources) | Text of one message identified by channel and message ID. |
| [Figma](work.md#selected-work-resources) | One design node. Name, type, and its own text when the selected node is a text node. |
| [Linear](work.md#selected-work-resources) | One issue. Title, description, and state. |
| [Facebook](work.md#selected-work-resources) | One published Page post. Post text or story text when present. |
| [Granola](work.md#selected-work-resources) | One note's title and existing summary. A generated summary is required. |
| [Feishu / Lark Mail](work.md#selected-work-resources) | One mailbox message in either region. Subject and plain-text body or preview. |
| [Higgsfield](#media-job-receipts) | Status of an existing media request by UUID. |
| [fal.ai](#media-job-receipts) | Status of an existing queue request by model and request UUID. |

## Gmail

Enable the Gmail API for your Google project, configure its OAuth consent
screen, and create an OAuth client of type Desktop app. Download its JSON
file to a private directory on the collector device. The guided setup above
authorizes your mailbox with it: your browser opens Google's sign-in page,
you sign in and allow read-only access, and the setup saves the credential.
While an external consent screen's publishing status is Testing, Google
ends such a sign-in after seven days; sign in again then. An internal app of
a Google Workspace organization is not limited this way.

To authorize by hand instead, use offline access and the
`https://www.googleapis.com/auth/gmail.readonly` scope. The credential
file is an authorized-user JSON object with `type` set to
`authorized_user` and the fields `client_id`, `client_secret`, and
`refresh_token`. `timneh collect linger setup --google-credential FILE`
takes such a file, if only you can read it.

If you already have the Google Cloud CLI, you can generate the credential
file with your OAuth client JSON. Use a dedicated directory for this
authorization so you keep your usual Cloud CLI configuration:

```sh
mkdir -m 700 /path/to/private/gmail-adc
CLOUDSDK_CONFIG=/path/to/private/gmail-adc gcloud auth application-default login \
  --client-id-file=/path/to/private/gmail-client.json \
  --scopes=https://www.googleapis.com/auth/gmail.readonly
```

Use the `application_default_credentials.json` in that directory.
[Google Cloud CLI reference](https://docs.cloud.google.com/sdk/gcloud/reference/auth/application-default/login)

Add an entry of kind `gmail-label` to the selection. Use the label ID,
such as `INBOX`, as its `id`. Linger collects plain-text bodies and selected
headers. An HTML-only message uses the Gmail snippet when available. Oversized messages use a snippet and
headers, with `body_omitted` set to `message_too_large` in the record.
Attachments stay in Gmail. The selected label filters collection, and the
OAuth grant applies to the mailbox. Use a new selection name and credential
file when changing accounts.

## Slack

Install a Slack app in the workspace and grant its bot the history scope
for the selected channel. For a public channel use `channels:history`.
For a private channel use `groups:history`. Add the bot to the channel.
Save the app's token locally in a JSON file with a single `token` string
field. [Slack API reference](https://docs.slack.dev/reference/methods/conversations.history/)

Add an entry of kind `slack-channel` with the channel ID from Slack.
Linger collects top-level messages and broadcast replies in that channel's
history. Other replies stay in Slack.

## Selection file

Save a local resource selection file. Each entry names one resource and the
local credential file that has read access to it.

```json
{
  "resources": [
    {
      "name": "inbox",
      "kind": "gmail-label",
      "id": "INBOX",
      "credential_file": "/path/to/private/gmail.json"
    },
    {
      "name": "release-channel",
      "kind": "slack-channel",
      "id": "C0123456789",
      "credential_file": "/path/to/private/slack.json"
    },
    {
      "name": "project-roadmap",
      "kind": "notion-page",
      "id": "RESOURCE_ID",
      "credential_file": "/path/to/private/notion.json"
    }
  ]
}
```

```sh
timneh collect add linger --profile Work \
  --set sources_file=/path/to/private/resources.json
```

Select up to 128 resources, including up to 16 Gmail labels. Use a unique name of up to 64 lowercase letters,
digits, and hyphens, starting with a letter or digit. Keep the resource
selection and credential files private. The collector setting stores the
selection file's path. The adapter reads its contents, resource IDs, and
credentials locally. When a provider cannot identify the account in its
response, keep a given credential file bound to the same account.

## Choose apps

To read only some apps, set `connectors` to a JSON array of connector
IDs. Approval refuses a selection that names a resource of another app,
and collection leaves such resources out. Without the setting, every app
is enabled. The Workbench Hub fills in this setting from the apps you
choose when you install Linger.

```sh
timneh collect add linger --profile Work \
  --set sources_file=/path/to/private/resources.json \
  --set 'connectors=["gmail","notion"]'
```

| Connector ID | Resource kinds |
| --- | --- |
| `gmail` | `gmail-label` |
| `slack` | `slack-channel` |
| `outlook-mail`, `outlook-calendar` | The kind of the same name |
| `google-calendar`, `google-drive`, `google-meet` | The kind of the same name |
| `calendly`, `canva` | The kind of the same name |
| `github` | `github-issue`, `github-pull-request` |
| `notion` | `notion-page` |
| `discord` | `discord-message` |
| `figma` | `figma-node` |
| `linear` | `linear-issue` |
| `facebook` | `facebook-page-post` |
| `granola` | `granola-note` |
| `lark-mail` | `lark-mail` |
| `higgsfield` | `higgsfield-job` |
| `fal` | `fal-job` |

Approval validates the local selection and credentials for each entry
and checks remote access for the first entry by name. The first full poll
checks each entry. Collection stores progress separately for each entry.
If one fails during collection, work continues on the other entries and
the failed entry is retried on the next sweep.

For individual resources, each poll reads the current snapshot. When a
snapshot changes, the new record links to the previous record. A record's
source metadata includes the selected name, reader kind, and an opaque
resource binding. Changes between polls and history before the first poll
are outside the capture scope. You can edit the selection file to add or
remove entries. Unchanged entries keep their progress. Removing an entry
ends its collection and its existing records remain subject to retention.

| Reader group | Supported resources and setup |
| --- | --- |
| [Productivity](productivity.md) | Outlook mail and calendar, Google Calendar, Drive and Meet, Calendly, Canva |
| [Work](work.md) | GitHub issues and pull requests, Notion pages, Discord messages, Figma nodes, Linear issues, Facebook page posts, Granola notes, Lark mail |
| Media jobs | Status receipts for explicit request IDs, described below |

### Media job receipts

Each media job credential file contains one `token` string with the copied
API key. The reader records only an existing request's status.

| Kind | Resource ID |
| --- | --- |
| `higgsfield-job` | Request UUID |
| `fal-job` | `owner/model/request-uuid`. Use the base model app even if the job was submitted to a model endpoint path. |

The status endpoints are documented in the
[request quick start](https://open.higgsfield.ai/quick-start) and the
[queue status reference](https://fal.ai/docs/api-reference/inference-api/queue/status).

## Collect and review

Approval shows the destination profile and retention. To run one approved
source, use its source ID from `timneh collect list`:

```sh
timneh collect run --source SOURCE_ID --once
```

Collection stores a copy. Later source deletions, Gmail label removals,
and Slack edits do not automatically remove or revise previously collected
records. The source's Timneh retention policy applies to its copies.

When a resource cannot be read, the collection error names the resource and
its app, such as `inbox (gmail)`. When Google no longer accepts a saved Gmail
sign-in, the error says so; sign in again with
`timneh collect linger setup --sign-in`.
