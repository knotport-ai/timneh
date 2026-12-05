# Linger

Read this when the person asks to set up Linger, collect a connected app or
find why Linger is not collecting. The owner adds and removes apps one at a
time in the Workbench Hub. Each app row shows what to say to the agent on
the collector device, such as “Set up Gmail in Linger”, “Sign in to Gmail
for Linger again” or “Fix the Slack credential for Linger”. Match these
requests for any app and in any language.

Work on the collector device and set up or fix only the app the person
named. If setup is requested without an app, ask which one. Keep all
credentials on that device.

## Report first

Run `timneh collect linger status --json` before changing anything.
Each entry in `apps` gives its Hub membership in `added` and its setup
state in `state`. Report the named app's `name`, whether it is added,
its `text` and resource names. For general status, report each listed app.
Report the source's approval and profile, last run, any `error` and records
count when available. An app-specific `next` names one app in `next.app`.
If the requested app is absent or `next.app` names another app, run
`timneh collect linger status --app APP --json`. Use the app's `connector`
ID as APP. Give `next.text` and offer `next.say` and `next.command` when
they apply. If there is no collector, follow [collecting.md](collecting.md).
If `installed` is false, install Linger through the Hub or with
`timneh hub install linger`.

For “Why is Linger not collecting?”, run `timneh collect linger status --verify --json`.
Include `--app APP` if the person named an app. This checks saved Google
sign-ins with Google and reads no mail. Report the state and name any app
and resource identified in the error.

## Set up one app

Use `timneh collect linger setup --app APP --json` with the app's ID on
every setup step. It also adds the app to the Hub if needed. Use the same
command when Linger already collects other apps. Setup resumes where it
stopped. Setup and unfiltered status update the Workbench Hub when signed
in as the owner.

An app added in the Hub needs device approval before collection. When the
owner removes an app in the Hub, collection for it stops on the next run
and its records stay. Removing the last app pauses the source. Status
reports `removed` until the next setup updates the saved app list. Set up
a removed app again only if the person asks.

After setup or a credential repair, run status again and report. If
`next.step` is `run` and no collector is running, offer
`timneh collect run --source linger --once`.

## Set up Gmail

The person uses their own Google OAuth client: an OAuth client of type
Desktop app in their own Google Cloud project, with the Gmail API enabled.
Its downloaded JSON file stays on the device. Follow the steps still needed.
When adding Gmail to an existing source, read [Approve collection](#approve-collection)
before the step that can make Gmail ready.

1. Ask which Gmail labels to collect (`INBOX` for the inbox, or a label ID
   such as `Label_12`) if they have not chosen them. Write the selection
   with `timneh collect linger setup --app gmail --gmail-label INBOX --json`.
   Repeat `--gmail-label` for each chosen label.
2. Ask where the OAuth client file is on the device. Then run
   `timneh collect linger setup --app gmail --google-client FILE --json` with that path.
   Tell the person that their browser opens Google's sign-in page and that
   they sign in and allow read-only Gmail access there themselves. Do not
   open, follow or fetch that page. The command waits, saves the sign-in in a
   private file on the device and prints no secret.
   - With an authorized-user file they already have, such as one the Google
     Cloud CLI wrote, use `timneh collect linger setup --app gmail --google-credential FILE --json`.
     The file must be readable by them only.
   - A closed tab or a refused consent saves no new sign-in. Run the same
     command when they are ready.
   - When the saved sign-in expired or was revoked, run
     `timneh collect linger setup --app gmail --sign-in --json`.
3. When Gmail is ready and needs approval, follow [Approve collection](#approve-collection).

## Other apps

Use the named app's status to find what it still needs. Have the person
prepare its resources or fix its credential locally using the Linger README.
When the app is ready and needs approval, follow [Approve collection](#approve-collection).

## Approve collection

Before prompting, tell the person which app and resources will be collected,
the destination profile and how long records are kept. Have them confirm
in the device prompt.

- For a new source, ask which profile receives the records. Offer the
  profiles `timneh profiles --json` lists. Run
  `timneh collect linger setup --app APP --profile NAME --yes --json`.
  Records are kept until removed by default. Pass `--keep-days DAYS` if
  the person chose a retention period.
- For an existing source, run `timneh collect linger setup --app APP --yes --json`
  when the app is ready. If a setup step can make the app ready, include
  `--yes` in that step so setup can prompt in the same run. The prompt names
  the app, its resources and the existing profile. Setup keeps the source,
  profile, retention and cursor.
  Exit 4 means the addition was not approved and nothing changed.
  If an older node says to run `timneh collect remove linger` and set up
  again, relay that instruction and ask before removing anything.

## Never

- Ask for, accept or repeat a password, client secret, token, refresh token or
  authorization code in chat, or print a credential file.
- Read the person's mail or other app data to check the setup.
- Approve collection, sign in or consent for the person.
