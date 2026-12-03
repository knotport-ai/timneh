# Let a contact read one answer

When the owner names one order, decision or entry, keep the grant to that
entry. Resolve the entry in its Profile and the paired contact's verified
root. Ask which one if either name matches more than one. Confirm the
purpose and the absolute deadline with its time zone when either is unclear.

Draft the selected entry into a private file. Keep the operation ID (a
fresh UUID) for this decision and for any retry after a lost response.
Use the source version from the draft and the verified root throughout.

```sh
timneh context-review draft <entry> --recipient <root> --output <new-file>
timneh context-review read-preview <entry> --recipient <root> --source-version <n> --input <new-file> --profile <profile> --purpose <purpose> --until <deadline> --operation-id <uuid>
```

Show the verified contact, order, exact reviewed text, purpose and deadline
together. Let the owner edit or cancel. Refresh the preview after an edit.
Use the latest digest for the owner's final device confirmation.

```sh
timneh context-review allow-read <entry> --recipient <root> --source-version <n> --input <new-file> --profile <profile> --purpose <purpose> --until <deadline> --operation-id <uuid> --digest <digest> --yes
```

Report the last confirmed step. A grant offer can be waiting for the
recipient to accept. A completed read needs its own receipt. If this node
cannot enforce the one-entry scope, explain that it needs an update.
Cancel ends this decision. Never substitute sending an entry copy or
opening the entire Profile.

When the owner asks who can read the answer or whether a read was
acknowledged, list access for the selected entry. Match the verified
contact and purpose. Report pending acceptance, an active permission and
the latest evidenced read separately. A failed verification leaves the
acknowledgment unconfirmed.

```sh
timneh context-review read-status --entry <entry>
```

On an explicit request to stop future reads, select the exact grant
from that list. If several grants match, ask which one. Stop the
selected grant and verify its new state. An earlier recipient copy can
remain with its holder.

```sh
timneh context-review stop-read <grant>
timneh context-review read-status --grant <grant>
```

## Agree on how the answer may be used

When the owner asks for a controlled read, identify the paired contact,
the purpose, when new reads end, and when use of the received answer
ends. Ask for the exact model endpoint only if the owner wants to allow
a model call. An empty destination list blocks model calls. Version 1
also blocks forwarding and file export.

Use the same scoped preview and confirmation as above. Add
`--use-until <deadline>` to both commands. For each exact model endpoint
the owner authorized, add `--model-destination <endpoint>` to both.
Show the two absolute deadlines and all destinations before confirmation.
If the required rules are unsupported, report the refusal. Changing the
terms requires a fresh decision. A new offer has its own grant. When the
owner asks to replace an earlier grant, identify it and stop its future
reads as part of the requested change.

On the recipient's request to inspect an offer, read its terms and show
the verified source, purpose, deadlines and destinations. Ordinary offers
may carry a recipient promise. A controlled offer needs the viewer that
supports the displayed rules. Accept only the exact offer the recipient
chooses, using its digest and one operation ID retained across retries.

```sh
timneh context-review read-offers --grant <grant>
timneh context-review accept-read <grant> --digest <rule-digest> --operation-id <uuid> --yes
```

Acceptance establishes agreement to those rules. A later read has its
own receipt. Controls apply inside the managed viewer. Someone who
independently holds plaintext controls that copy.

## Open an answer in the controlled viewer

On the recipient's request to read a controlled offer they accepted, use
the named grant. Reading acquires a sealed answer for this device. Status
shows its source, rules and deadlines. Open the answer in the person's
interactive terminal. Keep reviewed text out of logs and agent chat.

```sh
timneh context-review viewer read <grant>
timneh context-review viewer status <grant>
timneh context-review viewer open <grant>
```

A model call is a separate action. On an explicit request, match its
destination exactly against the accepted list. Show the owner whether
the full answer or a local summary will be sent. Use the selected form
and report the actual outcome. A connection failure can leave delivery
unknown. A successful endpoint response acknowledges the request; it
does not establish what a model did with the input.

```sh
timneh context-review viewer model <grant> --destination <approved-url>
timneh context-review viewer model <grant> --destination <approved-url> --summary
```

Forwarding and file export are unavailable under this version of the
rules. Keep summaries inside the same restrictions. Once use expires,
the owner needs a new authorized read before the viewer can show or use
another answer.

## Check or report a completed disclosure

When an approved endpoint acknowledges a request, the viewer records a
local incident ID if it can save the observation. List these observations
to see which are still pending. A blocked action stays on this device.
An uncertain delivery has no confirmed incident to report.

```sh
timneh context-review viewer reports --grant <grant>
timneh context-review viewer report <incident-id>
```

Submit the selected incident when the recipient asks to report it to the
source. Retry with the same ID after a lost response. A historical report
can be verified after revocation. It grants no new access. Describe a
verified report as the named recipient's account of the disclosure.
When the source has no verified report, say subsequent use is unknown.
