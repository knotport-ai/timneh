# Selected work resources

Use the `timneh-adapter-linger` program with a local resource selection
file. Each entry names one object using `name`, `kind`, `id` and an absolute
`credential_file` path. Use a unique lowercase name for each entry.

```json
{
  "resources": [
    {
      "name": "release-issue",
      "kind": "github-issue",
      "id": "example/project/12",
      "credential_file": "/path/to/private/github.json"
    }
  ]
}
```

```sh
timneh collect add /path/to/timneh-adapter-linger --profile Work \
  --set sources_file=/path/to/private/resources.json
```

Use a separate credential file for each provider. The JSON field is `token`
unless indicated below. Keep the selection and credentials on the collector
device. The adapter polls only the selected IDs and records text snapshots
when their contents change. It uses fixed provider API endpoints.

| Kind | ID format | Credentials and captured content |
| --- | --- | --- |
| `github-issue`, `github-pull-request` | `OWNER/REPOSITORY/NUMBER` | Use a fine-grained token for the selected repository with Issues or Pull requests read permission, respectively. Captures title, description and state. [Issues](https://docs.github.com/en/rest/issues/issues#get-an-issue), [Pull requests](https://docs.github.com/en/rest/pulls/pulls#get-a-pull-request) |
| `notion-page` | Page UUID | Use a connection with Read content and access to the selected page. Imports Notion-flavored Markdown. Inaccessible or truncated content may produce a partial snapshot marked `provider_truncated`. Known signed asset URLs are removed. [Notion API](https://developers.notion.com/reference/retrieve-page-markdown) |
| `discord-message` | `CHANNEL_ID/MESSAGE_ID` | Use a bot token. Give the bot View Channel and Read Message History for the selected channel, plus the Message Content intent when required. Captures the message text. [Discord API](https://docs.discord.com/developers/resources/message#get-channel-message) |
| `figma-node` | `FILE_KEY/NODE_ID` | Use a personal access token with `file_content:read`. Use the node ID from the selected node's URL, such as `9-2` or `9:2`. Captures the node name, type and its own text when it is a text node. [Figma API](https://developers.figma.com/docs/rest-api/file-endpoints/#get-file-nodes) |
| `linear-issue` | Issue UUID or issue identifier such as `ENG-12` | Use a read-only API key for the relevant team, or add `"auth":"oauth"` with an access token granted Linear's `read` scope. Captures title, description and state. [Linear API](https://linear.app/developers/graphql) |
| `facebook-page-post` | `PAGE_ID_POST_ID` | Use the owning Page's access token with `pages_read_engagement`. Captures published post text or story text when present. [Meta Page Post API](https://developers.facebook.com/docs/graph-api/reference/page-post/), [Meta Page Feed API](https://developers.facebook.com/docs/graph-api/reference/page/feed/) |
| `granola-note` | Granola `not_` note ID | Use an API key with access to the selected note. API keys are available on Business and Enterprise plans. Captures the title and existing summary. Notes without a generated summary are unavailable through the API. [Granola API](https://docs.granola.ai/introduction) |
| `lark-mail` | `REGION/MAILBOX_ADDRESS/MESSAGE_ID`, where the region is `lark` or `feishu` | Set `user_access_token` in the credentials file. Use `mail:user_mailbox.message:readonly` and the subject and body field permissions for the selected mailbox. Captures subject and plain-text content or preview. Replace the local user access token when it expires. [Feishu API](https://open.feishu.cn/document/mail-v1/user_mailbox-message/get), [Official Lark CLI reference](https://github.com/larksuite/cli/blob/main/skills/lark-mail/references/lark-mail-message.md) |

Media, attachments, comments and transcripts are outside these snapshots.
The adapters do not open URLs embedded in a provider response.
