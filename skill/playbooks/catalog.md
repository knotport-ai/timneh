# Organizing and retiring context

Use the connected node and check its `node_operations` catalog before
calling owner or organization operations. Apply existing approvals only
when the node requires them.

- **Folders and topics.** A directory or topic is a reference to existing
  entries. It cannot share an entry or grant access to its profile. Use
  the catalog's collection list and entry list operations to navigate.
  For an explicit organizing request, create or update links in the
  chosen collection. Unlinking leaves the entry and its other links intact.
- **Organization knowledge.** For a requested proposal, use
  `knowledge_submit` for the chosen organization, profile, and content
  class. A correction identifies the existing topic and current revision.
  Pending candidates are separate from published knowledge. Use
  `knowledge_review` to review and `knowledge_decide` to publish only the
  explicitly chosen candidate at the current revision. Publishing requires
  the right role and an independent editor. Use `knowledge_list` for
  effective knowledge. Avoid moving private context into a proposal unless
  the person chose that content for review.
- **Archive and erasure.** Use `context_delete` to archive a specified
  entry. It hides the entry from ordinary reads and retains its history.
  Only for an explicit request to erase an exact collected record on a
  known node, use the owner's `record_erase`. It removes the live record
  and search terms, makes dependent resume material ineligible on recheck,
  and suppresses matching collector replay. Other collection scopes,
  independent copies, exports, and older backups are separate. A restore
  from before the erasure can recover the record unless the later marker
  is preserved and applied before reads. Report the actual scope and never
  archive or erase based on a vague match.
- **Continue a project.** Use the existing profile and task's bound project
  in [tasks.md](tasks.md). A folder, topic, or repository address alone
  grants no further access.
