# Selected mail, calendar, file and design resources

Each entry in a resource selection contains its own `kind`, `id` and
absolute `credential_file` path. Each adapter request reads the configured
resource. Use the API's resource identifier as shown below. Keep the
credential JSON in a private directory on the collector device.

For a provider access token, use a JSON file with one `token` string
containing the token for that provider. For OAuth access tokens, update the
same private file when the token expires. The Outlook resources use the
signed-in user's own Microsoft Graph API context.

## Outlook

| Kind | Example ID | Microsoft Graph delegated permission | Captured fields |
| --- | --- | --- | --- |
| `outlook-mail` | `AAMkExample=` | `Mail.Read` | Subject, plain-text body or preview, sender, received or sent time, attachment indicator |
| `outlook-calendar` | `AAMkEventExample=` | `Calendars.Read` | Subject, body preview, UTC start and end, location, organizer, all-day and cancellation status |

Use the ID Microsoft Graph returns for the message or event. Prefix an
immutable Graph ID with `immutable:`, for example
`immutable:AAkExample=`. Immutable IDs can survive moves within the same
mailbox. Outlook attachment contents and event HTML stay in Microsoft
Graph. [Get message](https://learn.microsoft.com/en-us/graph/api/message-get?view=graph-rest-1.0),
[Get event](https://learn.microsoft.com/en-us/graph/api/event-get?view=graph-rest-1.0),
[Outlook immutable IDs](https://learn.microsoft.com/en-us/graph/outlook-immutable-id).

## Google Workspace

Google resources also accept an offline authorized-user OAuth JSON file
with `type` set to `authorized_user` and the fields `client_id`,
`client_secret` and `refresh_token`. Enable the corresponding API in your
Google project and authorize it with the scope below. The adapter exchanges
the refresh credential with Google's OAuth endpoint. You can follow the
[Gmail setup](README.md#gmail) to generate a dedicated authorization file
and substitute the scope for the selected service.

| Kind | Example ID | Google OAuth scope under `https://www.googleapis.com/auth/` | Captured fields |
| --- | --- | --- | --- |
| `google-calendar` | `calendar@example.com/eventid123` | `calendar.events.readonly` | Title, plain description, status, location and start/end. All-day events keep date values. |
| `google-drive` | `1ExampleDriveFileId` | `drive.readonly` | Name, MIME type, last modification, trash status and description or a Google Docs plain-text export. |
| `google-meet` | `conferenceRecords/example123` | `meetings.space.readonly` | Conference start, end, record expiration and space resource name. |

Calendar uses the actual calendar ID followed by a slash and the event ID
from the API. Calendar descriptions containing HTML stay in Calendar.
[Google Calendar events.get](https://developers.google.com/workspace/calendar/api/v3/reference/events/get).

Drive exports the selected, downloadable Google Docs document as plain
text. For other MIME types it reads the selected file's metadata. A Drive
token authorized with `drive.file` also works for files the user has
specifically authorized that app to access. [Drive files.get](https://developers.google.com/workspace/drive/api/reference/rest/v3/files/get),
[Drive files.export](https://developers.google.com/workspace/drive/api/reference/rest/v3/files/export),
[Drive export formats](https://developers.google.com/workspace/drive/api/guides/ref-export-formats).

Meet uses the conference record ID from the API, with the
`conferenceRecords/` prefix optional. The record is a single meeting
instance. Participants, recordings, and transcripts stay in Meet.
[Meet conferenceRecords.get](https://developers.google.com/workspace/meet/api/reference/rest/v2/conferenceRecords/get).

## Calendly

Use kind `calendly` with the scheduled event ID, for example
`12345678-abcd-4321-8234-123456789abc`. This is the final segment of the
event's API URI. Use a Personal Access Token or an OAuth token with
`scheduled_events:read` access. Collection captures the event name, start,
end, status and location type. Guest details, meeting notes, and join URLs
stay in Calendly. [Calendly Get Event](https://developer.calendly.com/api-docs/calendly-api/scheduled-events/get-scheduled-event).

## Canva

Use kind `canva` with the API design ID, for example `DAGExample`.
Authorize your Canva integration for the user's design metadata with
`design:meta:read`. Collection captures the design title, creation and
modification times, and page count when available. Design contents,
thumbnails, and temporary edit and view URLs stay in Canva.
[Canva Get design](https://www.canva.dev/docs/apps/rest-apis/reference/designs/get-design/).
