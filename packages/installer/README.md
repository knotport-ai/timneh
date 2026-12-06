# timneh

This package is not yet published to npm. The commands below describe how
it will work once it is. Until then, install Timneh with the install script
in the [installation guide](../../docs/install.md).

Installs Timneh, your own context node, on macOS 14 or later on Apple
silicon and on Linux on arm64 or x86-64 with glibc 2.34 or later. Support
for Intel Macs and Windows is planned.

```sh
npx timneh install
```

Or keep the command:

```sh
npm install -g timneh
timneh install
```

`timneh install` runs the install script of the Timneh release this package
version names: package `X.Y.Z` installs `vX.Y.Z`. The
script downloads the node archive for this computer, checks it against the
SHA-256 it carries, and installs it as your user. Nothing runs with `sudo`.
Run `timneh install --dry-run` to see what it would download and run, and
`timneh install --help` for every option, such as `--client-only`,
`--skill codex|claude|all`, `--no-connect` and `--no-scanner`.

After that, every other `timneh` command runs the installed Timneh. Update
your node with `timneh node update`. Updating this package does not change
the node, and `timneh install` does nothing once Timneh is installed.

## What it installs

- The node and its releases in `~/.timneh/node`.
- The `timneh` and `timneh-node` commands in `~/.local/bin`.
- The agent skill, in `~/.agents/skills/timneh`, with a link to it from
  `~/.claude/skills/timneh` when Claude Code is installed.
- A login job that starts the node, and one for the collector.

`npm uninstall -g timneh` removes this package only. To remove Timneh, see
the uninstall steps in the installation guide.

## Network

The script downloads with `curl`, which reads `HTTPS_PROXY` and
`CURL_CA_BUNDLE`. When they are not set, npm's `https-proxy` (or `proxy`)
and `cafile` settings fill them. `TIMNEH_RELEASE_BASE_URL` names a mirror
of the same release files; their SHA-256 is still checked.

## Licence

This package, the launcher and the install script, is under the Apache
License 2.0. It contains no part of Timneh itself. The Timneh node it
downloads is under its own terms, shipped as `LICENSE` in each node archive.
