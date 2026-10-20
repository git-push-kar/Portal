# Security policy

Portal handles private files and link metadata, so security reports are
treated as sensitive.

Do not open a public issue for a suspected vulnerability. Once the project has
a public repository host, use that host's private security-advisory feature and
include:

- affected component and version/commit,
- reproduction steps or a proof of concept,
- impact and required attacker position,
- any suggested mitigation.

Until a hosting contact exists, keep the report local to the maintainers.
A dedicated security contact will be published before any binary release.

## Supported versions

No version is supported for production use. Phase 0 code is experimental and
may contain incomplete security controls.

## Scope

High-priority areas include pairing secrecy, handshake authentication, key
storage, path traversal, risky-file handling, relay confidentiality, replay
protection, and relay abuse controls.
