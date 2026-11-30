# Contributing to Timneh

Use this repository for SDK changes, adapter contributions, skill fixes,
client interface documentation and examples. The Timneh node is published
here as release archives, but its source is not in this repository: report
node problems as issues. Search existing issues first. For a new adapter,
describe the source format, how someone selects the input, which record
kinds it emits, and how to create a small synthetic sample.

## Submit an adapter

1. Follow [Build an adapter](docs/write-an-adapter.md) to run the journal example and its contract check.
2. Put a contributed adapter in `adapters/community/<name>/`. Include its build steps, supported platforms, declared inputs, a synthetic fixture and expected output.
3. Add tests for replay and the input errors the user is likely to encounter. Run the checker against the program you intend a collector to start.
4. Open a pull request in this repository with the commands you ran and their results.

## Submit an SDK change

Describe the caller, operation and expected node behavior. Update the SDK documentation and the smallest example that demonstrates the change. Show how the client handles denial or expiration if the change depends on a permission or session.

## Checks

Run the checks for the part you changed and say in the pull request which ones you ran:

- `python3 scripts/checks.py` and `python3 -m unittest discover -s scripts -p 'test_*.py'` for every change;
- `cargo fmt --all -- --check` and `cargo test --locked --workspace` for the adapters, the adapter kit and the tools;
- `python3 scripts/check_skill.py` for the skill;
- `npm test` in `packages/sdk-js` for the SDK and in `packages/installer` for the installer.

Use synthetic data in examples, fixtures and issues. Open a private report for a security issue using [the security reporting instructions](SECURITY.md).

## Licence of contributions

A contribution is licensed under the licence of the folder it changes, as
[LICENSING.md](LICENSING.md) lists: the Apache License 2.0 for most of the
repository and the MIT License for `skill/`. Contributions come in under the
same licence they go out under (inbound = outbound). By opening a pull request you
confirm that you have the right to contribute it under that licence. No
separate contributor agreement is required.
