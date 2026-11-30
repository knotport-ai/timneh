## Summary

<!-- Title format: component/description. Explain what changed and why, within the linked issue scope. -->

## Required issue check

Every PR must be connected to an issue. If no issue exists yet, create the issue first so requirements stay outside the PR.

- [ ] I found and read the related issue before opening this PR.
- [ ] If no suitable issue existed, I created one first.
- [ ] This PR matches the issue acceptance criteria, or I updated/commented on the issue to explain the scope change.

Linked issue, using one of `Closes #123`, `Fixes #123`, `Resolves #123`, `Refs #123`, or an issue URL:

Closes #<!-- issue number -->

<!-- For another repository, use owner/repo#123 or the full issue URL. Use Refs for work that should leave the issue open. -->

## Type of change

- [ ] Bug fix
- [ ] Feature
- [ ] UX / design polish
- [ ] Infra / CI / tooling
- [ ] Docs
- [ ] Refactor / internal cleanup

## App scope

<!-- Check one. -->

- [ ] Official adapters / Hub
- [ ] Agent skill
- [ ] npm installer
- [ ] Protocol / schemas
- [ ] JavaScript SDK
- [ ] Rust adapter SDK
- [ ] Adapter example / contract checker
- [ ] Documentation / tooling
- [ ] Multiple surfaces

## Project board

- Status before merge: <!-- In Review / Testing. Record in the issue if no project board applies. -->
- Tier: <!-- T0 / T1 / T2 / T3 -->
- Area: <!-- Protocol / SDK / adapters / skill / installer / tooling / docs, or N/A -->

## Implementation notes

<!-- Important architecture decisions, data model changes, affected files, or follow-up constraints. -->

## Screenshots / recordings

<!-- Required for visible UI changes. Use the complete product flow and redact private data. Attach images or say N/A. -->

## Validation

<!-- Check everything that applies. Run commands from the named repository root and report exact commands plus any checks skipped. -->

- [ ] `python3 scripts/checks.py` (repository checks)
- [ ] `python3 -m unittest discover -s scripts -p 'test_*.py'`
- [ ] `python3 scripts/check_skill.py` (skill)
- [ ] `cargo fmt --all -- --check`
- [ ] `cargo test --locked --workspace --all-features`
- [ ] Adapter example exercised with the contract checker
- [ ] `npm --prefix packages/sdk-js test`
- [ ] `npm pack --dry-run` from `packages/sdk-js`
- [ ] `npm --prefix packages/installer test`
- [ ] Affected protocol examples and consumer behavior checked
- [ ] `git diff --check`
- [ ] Manual QA performed

Manual QA notes:

```text

```

## Risk / rollback

<!-- What could go wrong? How can we safely revert or disable this? -->

## Follow-ups

<!-- List known follow-up issues or TODOs that should not block this PR. -->

- [ ] None
