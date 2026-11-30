# Licensing

The code in this repository is open source. The Timneh node, which is
published as release archives and is not in this repository, is a free
download under its own terms.

## This repository

| Folder or file | Licence |
| --- | --- |
| Everything not listed below: the adapter kit (`adapters/`), the official adapters and the Hub (`hub/`), `tools/`, `examples/`, `spec/`, `docs/`, `scripts/` and `.github/` | [Apache License 2.0](LICENSE), with [NOTICE](NOTICE) |
| `packages/sdk-js/`, the JavaScript and TypeScript SDK | Apache License 2.0 ([LICENSE](packages/sdk-js/LICENSE)) |
| `packages/installer/`, the `timneh` npm installer | Apache License 2.0 ([LICENSE](packages/installer/LICENSE)) |
| `skill/`, the agent skill | [MIT License](skill/LICENSE) |
| `assets/`, the Timneh logos | Not licensed; see [Names and logos](#names-and-logos) |
| [LICENSE-NODE.md](LICENSE-NODE.md) | The text of the node terms, for reference; it is not a licence for anything in this repository |

Third-party crates that the adapters build with keep their own licences,
listed in [adapters/THIRD_PARTY_NOTICES.md](adapters/THIRD_PARTY_NOTICES.md).

## Release files

| File | Licence |
| --- | --- |
| `timneh-v*` and legacy `timneh-node-*` archives and everything in them | The [Timneh Node License](LICENSE-NODE.md), in the `LICENSE` file at the top of each archive. Third-party components keep their own licences and notices, in its `licenses` folder. The agent skill inside keeps the MIT License. |
| `timneh-scanner-*` archives | The Timneh Node License, with the notices of the components they bundle |
| `timneh-skill-*.zip` | MIT License, the skill's licence |
| Install scripts | Apache License 2.0 |
| Prebuilt adapter executables (`adapters-*` releases) | Apache License 2.0, built from `hub/adapters/` and `adapters/kit/` |
| npm packages `timneh` and `@timneh/timneh-js`, once published | Apache License 2.0 |

The Timneh Node License is not this repository's licence, and the Apache
and MIT licences here do not apply to the node. In short, you
may run the node for yourself and inside your own organization, on devices
you control. You may not distribute it, modify it, offer it as a hosted
service or run nodes for other people or organizations, or decompile it.
The scanner component archives are under the same terms.
[LICENSE-NODE.md](LICENSE-NODE.md) holds the full terms, and the copy in
each archive governs that release.

## Contributions

A contribution to a folder is licensed under that folder's licence: the
Apache License 2.0 for most of the repository and the MIT License for
`skill/`. No separate contributor agreement is required. See
[CONTRIBUTING.md](CONTRIBUTING.md).

## Names and logos

Timneh and Knotport and their logos, including the files in `assets/`, are
trademarks of Knotport. They are not covered by the Apache License 2.0 or
the MIT License, and neither licence grants the right to use them, other
than to say truthfully which software you run or build on.
