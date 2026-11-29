# Linger

Read this when the person asks to set up Linger, to collect their Gmail or
another connected app into Timneh, or why Linger is not collecting. Work on
the collector device where Linger is installed. Linger is an adapter: its
credentials stay on that device and its records go to the profile the person
names.

## Report first

Run `timneh collect linger status --json` on that device before changing
anything. Report, for each app it lists, its `name`, its `text` and the
names of its resources, then whether collection is approved and into which
profile, the last run and its `error`, and the records count. Give
`next.text` as the next step and offer `next.say`, the sentence the person can
use to continue. If `installed` is false, install Linger first through the
Hub or with `timneh hub install linger`. If there is no collector, follow
[collecting.md](collecting.md).

For “Why is Linger not collecting?”, run `timneh collect linger status --verify --json`.
It asks Google once whether each saved Google sign-in still works and reads no
mail. Name the app and resource the `error` names, and its state. While the
person's OAuth consent screen is in testing, Google ends a sign-in after seven
days, so an expired Gmail sign-in is expected then.

## Set up Gmail

The person uses their own Google OAuth client: an OAuth client of type
Desktop app in their own Google Cloud project, with the Gmail API enabled.
Its downloaded JSON file stays on the device.

1. Ask which Gmail labels to collect (`INBOX` for the inbox, or a label ID
   such as `Label_12`) and which profile receives the records. Offer the
   profiles `timneh profiles --json` lists.
2. Write the selection with `timneh collect linger setup --app gmail --gmail-label INBOX --json`.
3. Ask where the OAuth client file is on the device. Then run
   `timneh collect linger setup --google-client FILE --json` with that path.
   Tell the person that their browser opens Google's sign-in page and that
   they sign in and allow read-only Gmail access there themselves. Do not
   open, follow or fetch that page. The command waits, saves the sign-in in a
   private file on the device and prints no secret.
   - With an authorized-user file they already have, such as one the Google
     Cloud CLI wrote, use `timneh collect linger setup --google-credential FILE --json`.
     The file must be readable by them only.
   - A closed tab or a refused consent saves nothing. Run the same command
     when they are ready.
   - When the saved sign-in expired or was revoked, run
     `timneh collect linger setup --sign-in --json`.
4. Before approval, say plainly what will be collected and where: the apps
   and resource names, the profile, how long records are kept, and that the
   device asks them to confirm. Then run
   `timneh collect linger setup --profile NAME --yes --json`. The device's own
   prompt is the approval. Exit 4 means it was not approved and nothing
   changed.
5. Run `timneh collect linger status --json` and report. When the next step
   is the first run and no collector is running, offer
   `timneh collect run --source linger --once`.

Setup continues where an earlier run stopped, so repeat a step after an
interruption. Each setup and status run updates what the Workbench Hub shows
for Linger on that device.

## Other apps

Apps other than Gmail keep the manual steps in the Linger README. The status
names what each still lacks. Point the person to those steps; do not write
their credential files from chat.

## Never

- Ask for, accept or repeat a password, client secret, token, refresh token or
  authorization code in chat, or print a credential file.
- Read the person's mail or other app data to check the setup.
- Approve collection, sign in or consent for the person.
