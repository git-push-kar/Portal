# Phase 0 approach and implementation notes

**Date:** 2026-11-04
**Scope:** why Phase 0 was built the way it was, what each piece is for, which
tools were used, and what evidence exists for each claim.

This is the companion to [PHASE_0_REPORT.md](PHASE_0_REPORT.md). That document
records *results* and the go/no-go decision. This one records the *method*:
the order of work, the reasoning behind each choice, and the limits that follow
from those choices. Code references are to the current tree; unverified work is
labelled as such rather than implied to be complete.

## 1. What Phase 0 had to answer

Portal is a two-device product: Windows and Android, direct local transfer with
a relay fallback, no accounts, no cloud dependency. Before writing features, the
project needed answers to three questions that are expensive to change later:

1. **Can one protocol implementation serve both platforms?** If Windows and
   Android each grew their own pairing and transfer code, every security fix
   would have to be made twice and could drift.
2. **Can Portal actually receive content on each platform?** Windows drag and
   drop and Android cross-app drag are OS-level capabilities with real
   restrictions. A product built on either without evidence risks a redesign
   after the UI exists.
3. **What has to be written down before feature work?** Protocol, threat model,
   storage shape, compatibility claims. These are the documents that keep later
   phases honest.

Phase 0 was therefore a foundation phase, not a prototype of the product. It
deliberately produced no installer, no working transfer, no relay, and no
shipping UI.

### Why foundation first

Effort was placed where change is most expensive:

| Area | Cost to change later | Phase 0 treatment |
| --- | --- | --- |
| Identity, pairing, framing, path policy | High: touches stored data, wire format, and security claims | Implemented and tested in the shared core |
| Platform ingestion (drag/drop, Share) | High: depends on OS behaviour, not on Portal's code | Investigated with dedicated spikes |
| Storage schema | Medium-high: migrations after release are painful | Written as v1 SQL with invariants encoded as tests |
| UI, packaging, relay deployment | Low-medium: can be built against a stable core | Deliberately deferred |

## 2. Phase-wise view

The repository defines Phase 0 in detail and names Phase 4 for the relay. The
intermediate numbering is not fixed here; Phase 1 is described only by the
obligations the Phase 0 report already attached to it.

| Phase | Scope | Why at this point | State |
| --- | --- | --- | --- |
| 0 | Repository, shared core, FFI bridge, risk spikes, written verdicts | Establish the pieces every later phase depends on, and retire the unknown platform behaviours first | Complete, conditional GO |
| 1 | Trust boundary: keystore, QR-to-handshake binding, replay cache, SAS confirmation, authenticated session envelopes; Share target; native Windows drop target; packaging evidence | Security controls must exist before any multi-device test is treated as secure, and ingestion paths must be built on the platform decisions from Phase 0 | In progress; see [PHASE_1_STATUS.md](PHASE_1_STATUS.md) |
| 4 | Relay service | Rendezvous and ciphertext forwarding only matter once direct paths and sessions exist | Stub binary only |
| Later | Packaging, code signing, revocation, previewers and sandboxing, full UI, plugin isolation | Depends on decisions and formats frozen in earlier phases | Not started |

### Phase 0 work packages

Within the phase, work was ordered so that each package produced something the
next one could rely on:

| Package | Deliverable | Why it came here |
| --- | --- | --- |
| 0.1 Repository and workspace | Cargo workspace, crate boundaries, license, ignore rules, formatting | Gives every later change a stable home and a build that can be checked |
| 0.2 Shared core | `portal-core` modules for identity, pairing, framing, transport, session, transfer, policy, storage | The protocol is the product's load-bearing surface; UI cannot be designed against a missing core |
| 0.3 FFI bridge | `portal-uniffi` plus a Kotlin smoke test | Proves the core is reachable from the platform that cannot link Rust directly |
| 0.4 Platform spikes | `spikes/windows-drag`, Android overlay probe | Tests the two ingestion hypotheses in isolation, before app structure exists |
| 0.5 Android cross-build | `scripts/build-android.*`, generated `.so` | A core that only builds for Windows is not a shared core |
| 0.6 Evidence and documentation | Phase 0 report, protocol, threat model, compatibility, spike reports | Converts results and non-results into decisions the next phase can be held to |

## 3. Approach, in the order it was taken

### 3.1 One core, thin shells

The architecture puts all protocol logic in `portal-core` and gives each
platform a thin application layer over it. Rust was chosen because it can be
compiled for both Windows and Android, has mature cryptographic crates, and
makes memory-unsafe parsing code unnecessary for a component that handles
untrusted input.

The alternative — native Kotlin and C#/C++ implementations of the same protocol
— was rejected for drift risk: two implementations of a Noise handshake and a
path sanitiser will eventually disagree, and the disagreement is a security bug,
not a cosmetic one. A cross-platform runtime such as .NET MAUI was rejected
because Android and Windows still need different ingestion and storage
integration, so the shared part would shrink to the protocol anyway.

**Consequence:** the FFI boundary becomes a product surface. It must be narrow,
typed, and free of secrets in strings. Phase 0 exposes three functions and one
record, and the report flags that production APIs need typed errors.

### 3.2 Spike the unknowns, not the features

The platform work was placed in `spikes/` and the Android probe rather than in
product code:

- A spike can depend on platform APIs that would otherwise constrain the core
  crate's dependency graph and CI.
- A spike can be machine-checkable in isolation, so a failure is unambiguously
  the platform's behaviour rather than a product bug.
- A spike can be deleted or rewritten without migration concerns.

The Windows spike goes further than a demo: the exact extraction function used
by `DragEnter`/`Drop` is also run in the self-test against a real in-process
`IDataObject` (`SyntheticFiles`), which allocates moveable global memory and
returns `CF_HDROP` through `GetData`. That means the unattended test covers the
same `GetData → STGMEDIUM → DragQueryFileW → ReleaseStgMedium` path a real
Explorer drop uses, instead of testing a separate helper that could diverge.

An `--interactive` mode was added because the remaining questions (cross-app
delivery, folders, UIPI) cannot be answered without a human performing a drag.
Its message loop, deferred `WM_CLOSE`, and drag counters exist so that a manual
run produces a record instead of an anecdote.

### 3.3 Make security invariants executable

The threat model lists invariants. Phase 0 encodes the subset that can be
checked without a network or a UI as tests, so a regression fails the build
rather than waiting for review:

| Invariant | Where it is enforced | Test |
| --- | --- | --- |
| A frame cannot force unbounded allocation | `framing::FrameDecoder::next_frame` rejects a declared length above 1 MiB before reading the payload | `rejects_oversized_length_before_buffering_payload` |
| Received paths cannot escape the destination | `handlers::sanitize_rel_path` rejects absolute paths, drive letters, NUL, `..`, control characters, trailing dot/space, and reserved Windows names | `path_traversal_is_rejected`, `reserved_names_are_rejected`, `trailing_dot_or_space_is_rejected` |
| Risky file types are never auto-opened | `policy::should_auto_open` requires a known-safe extension, no risky extension, and no double extension | `risky_files_require_confirmation_but_never_auto_open` |
| Pairing payloads expire and are well-formed | `pairing::PairingQr::validate` checks version, exact field lengths, BLE hint length, and `exp > now` | `expired_payload_is_rejected`, `malformed_lengths_are_rejected` |
| Pairing secrets do not linger in memory | `PairingQr::drop` zeroizes the PSK | Covered by construction; no direct test |
| A wrong PSK cannot complete the handshake | `spikes::run_pairing_spike` and the wrong-PSK test | `wrong_psk_aborts_handshake` |
| Plaintext key material is never a database column | Schema stores `key_ref`/`mailbox_key_ref`, wrapped token blobs only | `schema_never_contains_plaintext_private_key_column` |

The tests are intentionally small and specific. They do not prove the product
secure; they pin the decisions most likely to be undone by later edits.

### 3.4 Freeze the data model before choosing a database driver

The SQLite schema exists as `crates/portal-core/migrations/0001_init.sql`,
embedded in the crate, but no driver is wired up. Writing the schema first
forced answers to questions that are awkward to change after data exists:

- **Secrets are references, not values.** `identity.key_ref` and
  `peer.mailbox_key_ref` are opaque handles for a platform keystore;
  `peer.fcm_token_enc` is explicitly encrypted. There is no column for a static
  private key or a pairing PSK, and a test asserts that.
- **Resume state is per item.** `chunk_state.bitmap` stores verified byte
  ranges so a restart never re-sends acknowledged chunks.
- **Policy is per peer, not global.** `peer_policy` carries metered limits,
  quiet mode, and scope switches, because a user may trust one device
  differently from another.
- **Audit is first class.** `audit_log` exists from v1 so security-relevant
  events have a home before features start emitting them.
- **Search is declared early.** `item_fts` is an FTS5 external-content table
  with insert/delete/update triggers, so item text is searchable without a
  second source of truth.

The driver, migrations runner, and platform-specific paths are Phase 1 work;
the schema is deliberately independent of them.

### 3.5 Prove every reachable target, then stop

The build matrix was pushed as far as the hardware allowed:

- Windows host build and tests via the GNU toolchain.
- `aarch64-linux-android` cross-build using NDK r27c clang as the linker, with
  the API 29 sysroot, producing `libportal_uniffi.so`.
- Kotlin bindings generated from the Windows DLL and executed on a desktop JVM.

Each step was a way of discovering a real integration problem early. The
cross-build required explicit NDK linker and sysroot configuration; the JVM run
required an explicit async runtime and `spawn_blocking` around the CPU-bound
handshake; folding both into CI keeps them from silently rotting.

The approach stops where the environment stops. There was no Android device,
emulator, or Android SDK, and no person available to perform a real drag, so no
result was invented for those cases.

### 3.6 Treat "not verified" as a deliverable

The Phase 0 report separates implemented controls from required-but-missing
ones, and the compatibility document states platform limits instead of
promising features. This is not modesty; it is a mechanism:

- Unverified behaviour becomes an explicit Phase 1 gate with an owner, rather
  than an assumption buried in a design.
- Claims in the README, compatibility document, and UI can be checked against
  the report, so marketing copy cannot outrun evidence.
- A future contributor can see why the Android overlay is not the ingestion
  path without re-reading the spike.

### 3.7 Put CI in place before it can run

`.github/workflows/ci.yml` was written even though the repository has no remote.
It defines three jobs: format/clippy/test on Windows, the Android aarch64
cross-build with NDK r27c, and Kotlin binding generation with the output
uploaded as an artifact. Writing it early fixed the expected commands and
toolchain versions in one place. The report is explicit that it has never
executed remotely, so it is configuration, not evidence.

## 4. Components: what exists and why

### 4.1 `portal-core`

One module per concern, no UI or platform dependencies.

| Module | What it does | Why it is shaped this way |
| --- | --- | --- |
| `identity` | 16-byte `DeviceId`, X25519 static keypair, `KeyStore` trait, BLAKE3 fingerprint | Fixed-length IDs keep the wire format and database simple; the trait lets Windows DPAPI and Android Keystore be implemented without changing protocol code |
| `pairing` | CBOR pairing payload, unpadded base64url, 120 s TTL, length validation, PSK zeroization, SAS derivation | A compact binary payload fits a QR code and has an explicit schema; validation happens before any key material is used |
| `spike` | Three-message Noise `XXpsk3` handshake with fixed keys | Isolates the cryptographic hypothesis from transport, storage, and UI |
| `framing` | 4-byte big-endian length prefix, 1 MiB ceiling, incremental decoder | Length-prefixed so it can sit on a stream or message transport, handles fragmented and coalesced reads, and bounds allocation |
| `transport` | `PathKind` priority, `PathQuality`, `Transport`/`ByteStream`/`Listener` traits, BLE size cap | Defines the seam every future path implements, and encodes path order as data rather than scattered conditionals |
| `session` | Rekey thresholds (1 GiB or 1 hour), session phases | Makes the rekey policy explicit before a transfer engine can ignore it |
| `transfer` | 256 KiB chunks, 8 in flight, `ChunkBitmap` with serialisable resume state | Chunk accounting is independent of transport and can be tested without a network |
| `handlers` | Item kinds, destination zones, risky/safe extension lists, double-extension detection, relative path sanitisation | Receiving untrusted names is unavoidable; a single sanitiser is easier to audit than per-platform checks |
| `policy` | `PeerPolicy` defaults and `evaluate_incoming` | Trust decisions belong in the core so both platforms apply the same rules |
| `rules` | Rule records with deterministic priority ordering | Establishes ordering semantics before user automation exists |
| `events` | `CoreEvent` enum and `EventSink` trait | A stable, named event vocabulary keeps UI and audit logging decoupled from core internals |
| `store` | Schema version and embedded v1 SQL | Keeps schema and code versioned together without committing to a driver |

Two deliberate non-decisions: `REPLAY_WINDOW` is defined but not enforced, and
`tracing` is a declared dependency with no call sites. Both are placeholders for
Phase 1, not controls that can be relied on. `ed25519-dalek` is likewise
declared for future signature work but unused.

### 4.2 `portal-uniffi`

The Kotlin-facing surface:

```text
coreVersion(): String
pairingSpike(): FfiPairingResult
suspend pairingSpikeAsync(): FfiPairingResult
```

`FfiPairingResult` is a flat record (`ok`, `sas`, `handshakeHashHex`,
`bothFinished`, `messages`, `elapsedMicros`, `error`) because UniFFI records map
cleanly to Kotlin data classes and avoid exposing Rust error types across the
boundary. The async export runs the CPU-bound handshake on
`tokio::task::spawn_blocking` so it does not block the async runtime.

The sync export also wraps the spike in a thread and falls back on
`join().unwrap_or_else(...)`. That guard only works in unwind builds; the
release profile sets `panic = "abort"`. Production FFI must not rely on catching
panics, and this is recorded here rather than presented as resilience.

### 4.3 `portal-relay`

A stub binary that prints `implemented in Phase 4`. It exists so the workspace,
CI, and repository layout include the relay from the start. No protocol,
storage, or deployment code is present, and nothing about relay confidentiality
or abuse resistance has been tested.

### 4.4 `spikes/windows-drag`

A standalone binary in the workspace with two modes:

- **Self-test (default):** initialises OLE, creates a hidden window,
  registers/revokes an `IDropTarget`, parses a synthetic wide `CF_HDROP`,
  extracts three paths through a real in-process `IDataObject`, and
  installs/removes a `WH_MOUSE_LL` hook.
- **`--interactive`:** creates a visible 620x320 window, registers the drop
  target before pumping messages, logs every drag enter/leave/drop with paths
  and file/dir/missing classification, counts hook calls (real vs injected), and
  prints a summary on close.

Design details worth keeping:

- `WM_CLOSE` posts a quit message instead of destroying the window, so
  `RevokeDragDrop` still receives a valid `HWND`. An earlier version destroyed
  the window first and reported `revoke_drag_drop=false`.
- The drop target reads only path strings via `DragQueryFileW`. It never opens,
  copies, or reads file contents, which keeps the spike consistent with the
  product's "drops are untrusted input" posture.
- The hook is observation-only. It is not an authorization mechanism and cannot
  read the dragged file.
- `dragDropEnabled` is false in the Tauri config because the planned Windows
  integration is a native OLE target, not Tauri's webview drag events. That
  integration does not exist yet.

### 4.5 `spikes/uniffi-kotlin`

A JVM smoke test that compiles the generated Kotlin bindings and calls both the
sync and async exports against the Windows DLL. It used IntelliJ's bundled
`kotlinc-jvm 1.7.10` and JNA because no Gradle dependency set was installed;
this is recorded as a limitation, not a supported build path.

The recorded values (`sync_sas=357903`, `async_sas=311141`) differ because Noise
generates fresh ephemeral keys per handshake, so each run has a different
transcript even with fixed static keys. That is expected, not a bug.

### 4.6 `apps/android`

An overlay probe, not a product app: a Compose activity that requests
`SYSTEM_ALERT_WINDOW` and notification permission, and a foreground service of
type `connectedDevice` that adds a right-edge `TYPE_APPLICATION_OVERLAY` view
with an `OnDragListener`. It logs drag actions, MIME types, and whether items
carry a URI/text/HTML. It does not open dropped URIs or read file contents.

The probe exists to answer the R1 question on real hardware. It was never
built, because no Android SDK or device was available. The manifest has no
Share intent filter yet; that is the required Phase 1 ingestion path.

### 4.7 `apps/windows`

A Tauri 2 scaffold with a static placeholder page, no tray, no pairing, no
transfer, and no compiled output. `apps/windows/src-tauri` is excluded from the
Cargo workspace so `cargo test --workspace` stays fast and does not require
WebView2 or Tauri build tooling. The exclusion is also why the scaffold's
compilation status is unknown.

### 4.8 Scripts and CI

| Path | Purpose | Note |
| --- | --- | --- |
| `scripts/build-android.sh` | Linux/macOS cross-build with NDK clang and API 29 sysroot | Used by CI's `android-core` job |
| `scripts/build-android.ps1` | Windows equivalent | Same environment variables, propagates the cargo exit code |
| `scripts/generate-bindings.ps1` | Builds `portal-uniffi` and runs `uniffi-bindgen` into `bindings/kotlin` | Generated bindings are ignored by Git |
| `.github/workflows/ci.yml` | Format, clippy, tests, Android cross-build, Kotlin binding generation | Never executed remotely |

## 5. Technology choices

| Choice | Version | Why | Cost or limit |
| --- | --- | --- | --- |
| Rust (edition 2021, stable, minimal profile) | 1.99.1 in the Phase 0 environment | Shared native core for Windows and Android; strong parsing and crypto ecosystem | FFI layer and cross-compilation add build complexity |
| `snow` Noise implementation | 0.9 | Widely used Noise framework; `XXpsk3` gives mutual static-key authentication plus proof of QR possession in one pattern | Handshake prologue and replay handling are still Portal's responsibility |
| `x25519-dalek` | 2 (static secrets, getrandom) | Standard static key agreement for Noise | Static keys must be stored by the platform keystore, which is not implemented |
| `ed25519-dalek` | 2 | Reserved for signed revocation and update metadata | Declared only; no call sites |
| `blake2` | 0.10 | Fixed-width SAS derivation from the handshake hash | Not a replacement for the handshake's own authentication |
| `blake3` | 1.5 | Fast content fingerprint; identity fingerprint | Per-item verification is not wired to a transfer engine |
| `ciborium` | 0.2 | CBOR fits a QR code and has an explicit, extensible schema | Wire-size ceiling is not enforced by the parser yet |
| `base64` | 0.22 | Unpadded base64url for QR payloads | Payload still needs a QR-capacity check in the UI |
| `zeroize` | 1 | Erases the pairing PSK on drop | Other secret copies (keystore buffers, session keys) need the same treatment |
| `thiserror` | 1 | Typed errors per module without a framework | FFI flattens errors into strings today |
| `serde` / `serde_bytes` | 1 / 0.11 | Derive-based encoding for payloads and records | Decoding limits must be enforced explicitly |
| `async-trait` | 0.1 | Object-safe async transport traits | Adds boxing; acceptable at the transport seam |
| `rand_core` / `OsRng` | 0.6 | OS randomness for IDs, keys, and PSKs | None specific |
| UniFFI | 0.32.2, `cli` + `tokio` | Generates Kotlin bindings and scaffolding from the Rust API; avoids hand-written JNI | Android loading, JNA packaging, and page-size alignment remain unverified |
| `tokio` | 1 (`rt-multi-thread`, `macros`) | Required by UniFFI's async runtime support and `spawn_blocking` | Runtime ownership inside an Android app needs design |
| `windows` crate | 0.58, `implement` feature | Safe-ish COM/OLE bindings and `#[implement]` for `IDropTarget` / `IDataObject` | Windows-only spike dependency; not part of the core |
| Tauri 2 | Scaffold only | Small native shell with a web UI, tray potential, and Rust integration | Not compiled; native OLE integration needs a plugin or subclassing |
| Kotlin + Compose, AGP | compileSdk 35, minSdk 29, Compose BOM 2024.12.01 | Standard Android UI stack; API 29 matches the compatibility floor | App and Gradle build never executed |
| JNA | 5.15.0 (`@aar`) | Required by generated UniFFI Kotlin bindings | ABI filters and packaging checks are pending |
| SQLite + FTS5 | Schema v1 | Single-file local store with full-text search; no server, no account | No driver or migration runner wired |
| Android NDK | r27c (27.2.12479018), clang, API 29 sysroot | Supported LLVM toolchain for `aarch64-linux-android` | Only arm64-v8a was built |
| GitHub Actions | `windows-latest`, `ubuntu-latest`, `Swatinem/rust-cache`, `nttld/setup-ndk` | Reproducible format/clippy/test and cross-build | No remote existed, so no job has run |

The dependency set is intentionally small. Every crate in `portal-core` is
either used by a Phase 0 subsystem or reserved for a named Phase 1 control; none
was added for convenience.

## 6. Verification: what counts as evidence

The rule applied throughout: a claim is a pass only when the exact command and
its output are recorded, on hardware that actually ran it. Everything else is
listed as unverified.

Locally verifiable and re-checked on 2026-11-04:

```text
cargo fmt --all -- --check                                  exit 0
cargo clippy --workspace --all-targets -- -D warnings       exit 0
cargo test --workspace
  portal-core unit tests        39 passed
  phase0 integration test        1 passed
  portal-uniffi tests            3 passed
  total                         43 passed, 0 failed
```

Platform evidence from the Phase 0 environment:

```text
Windows drag spike (self-test)
  ole_initialize=ok
  hdrop_count=1  hdrop_wide=true
  drop_object_extract_count=3  drop_object_extract_ordered=true
  register_drag_drop=ok  revoke_drag_drop=true
  mouse_hook_install=ok  mouse_hook_uninstall=true

Windows drag spike (--interactive, no human drag)
  interactive_window=ok  register_drag_drop=ok  awaiting_drop=1
  hook_calls=152  hook_injected_calls=0
  revoke_drag_drop=true  exit=clean

Kotlin/JVM
  kotlin_ffi=ok version=0.1.0 sync_sas=357903 async_sas=311141 messages=3

Android cross-build
  libportal_uniffi.so  948528 bytes  aarch64 API 29
```

Interpretation limits:

- The interactive run proves the harness survives a real message loop and tears
  down cleanly. It does **not** prove cross-app delivery; `drop_events=0`
  because nothing was dragged.
- The Kotlin run proves the bridge works on a desktop JVM with JNA. It does not
  prove the library loads on Android.
- The cross-build proves compilation, not loading or execution.

### Packaging measurement

A check added after the Phase 0 snapshot, on the cross-built library:

```text
readelf -lW target/aarch64-linux-android/release/libportal_uniffi.so
  LOAD  ... Align 0x1000
  LOAD  ... Align 0x1000
  LOAD  ... Align 0x1000
  LOAD  ... Align 0x1000
```

All four `PT_LOAD` segments are 4 KiB aligned. Devices configured with 16 KiB
pages (available from Android 15 on some hardware) require at least 16 KiB
alignment, so this artifact is expected to fail at `dlopen` there. The fix —
linking with 16 KiB max-page-size, or moving to an NDK/AGP combination that
aligns by default — has not been applied. Any device test run before it is fixed
will fail for a packaging reason and should not be read as an overlay or FFI
failure.

## 7. Decisions and trade-offs

1. **Share-first on Android.** R1 could not be executed, and static analysis
   shows the overlay cannot force a source app to start a global drag. The Share
   sheet (`ACTION_SEND` / `ACTION_SEND_MULTIPLE`) is therefore the required
   ingestion path; the overlay is best-effort and unverified.
2. **No accessibility-based scraping.** It would widen the attack surface and
   violate the product's security posture in exchange for convenience.
3. **OLE drop target as the Windows path.** It is the shell-supported way to
   receive files; the mouse hook stays observation-only and removable.
4. **QR is a bearer secret.** 120-second TTL, length-checked fields, zeroized
   PSK. The QR is not signed yet, so binding its fields into the Noise prologue
   is mandatory before release; a photographed QR must not be replayable.
5. **SAS confirmation is part of pairing, not optional UI.** A six-digit SAS
   derived from the handshake hash gives the user an out-of-band check that
   defeats an active pairing attacker who lacks the QR.
6. **Bounded framing.** A 1 MiB ceiling with rejection before buffering is a
   blunt limit, but it is easy to reason about and cheap to enforce.
7. **Chunk accounting separate from transport.** 256 KiB chunks and a bitmap
   make resume a core concern; the transport only moves bytes.
8. **Default-deny auto-open.** Risky extensions require confirmation; unknown
   and double extensions are never auto-opened. A filename is not a security
   boundary, so this is a usability guard, not a sandbox.
9. **Secrets by reference in the database.** `key_ref`-style columns keep
   plaintext key material out of SQLite; the keystore implementation is
   deferred, but the schema cannot quietly acquire a private-key column.
10. **Scaffolds stay unbuilt and excluded.** The Tauri crate is outside the
    workspace, so a broken scaffold cannot block core CI, and its status is
    reported as unknown rather than assumed.
11. **Relay is a stub.** Implementing relay before sessions exist would fix
    protocol decisions without the constraints that make them correct.
12. **No telemetry and no network service in Phase 0.** Nothing in the runtime
    opens a socket, so there is no accidental data collection to remove later.

## 8. Gaps carried into Phase 1

| Gap | Why it exists | Consequence |
| --- | --- | --- |
| No platform keystore implementation | Requires Windows DPAPI and Android Keystore integration in the app layers | Static keys cannot yet be stored securely; `KeyStore` is a trait with only a test implementation |
| No QR-to-handshake prologue binding | Deliberately deferred until the pattern was proven | A photographed QR could be replayed against a peer that accepts it |
| No replay cache or single-use enforcement | Needs persistent state and a session owner | QR and session replay protection is incomplete |
| No SAS confirmation UI | No UI exists | The handshake is proven, but the human check is not part of the flow |
| No authenticated envelope, counters, or rekey wiring | Session module defines thresholds; no engine consumes them | Message replay and rekeying are unprotected and untested |
| No transfer engine | Chunk accounting is standalone | No bytes have ever moved between devices |
| No relay | Stub only | Confidentiality and abuse controls are unverified by definition |
| No Android device test | No hardware, SDK, or emulator | Overlay, Share target, JNA packaging, and keystore behaviour are all unproven |
| No real cross-app Windows drag or UIPI test | Needs a person at the keyboard | Delivery and elevated-source behaviour are unproven |
| 4 KiB ELF alignment | Toolchain/linker defaults | 16 KiB-page devices will fail to load the library |
| CI never executed | No Git remote | Build and binding jobs are configuration, not evidence |
| Only `aarch64` built | Scope choice | armv7 and x86_64 are unvalidated |
| Tauri and Kotlin apps uncompiled | Environment lacked WebView2/Android SDK | App-layer integration risk is unknown |
| `REPLAY_WINDOW`, `tracing`, `ed25519-dalek` unused | Reserved for later controls | They must not be mistaken for implemented protection |

## 9. Phase 1 approach

The Phase 0 report's entry conditions remain authoritative. The order below is
the one their dependencies imply.

1. **Make the build trustworthy.** Get a CI remote running, then fix the 16 KiB
   ELF alignment and add Android packaging checks (JNA ABI, `jniLibs`, page
   size). This is first because every later device test depends on it, and
   because a red CI is cheaper to fix before more code lands.
2. **Close the trust boundary before calling any test secure.** Platform
   keystore, QR-field binding in the handshake prologue, replay cache and
   single-use QR enforcement, SAS confirmation flow, then authenticated message
   envelopes with counters and rekeying. These are protocol-visible changes and
   should land before a transfer engine depends on the current shapes.
3. **Build the required ingestion path.** Android Share target, with an item
   model that can carry URIs and multiple items. Retire the `CF_HDROP` folder
   question before freezing that model, because shell ID lists would change how
   items are represented.
4. **Put the Windows drop target on the real window.** Subclass the Tauri
   window or add a native plugin, then run the interactive R2 procedure against
   it, including UIPI. This is where the R2 claims get re-established on the
   actual product surface.
5. **Re-test platform capabilities where they matter.** The R1 device matrix
   belongs with the Android app and its Share target, not with a standalone
   overlay probe; the interactive R2 matrix belongs with the real window. Until
   then, the compatibility document should keep saying "unverified".

Deliberately not in Phase 1: relay implementation, installers, code signing,
UI polish, previewers, and plugin sandboxing. Each depends on a format or
component that Phase 1 is still defining.

## 10. Reproducing the Phase 0 checks

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

```powershell
# Windows drag spike, unattended
cargo run -p windows-drag-spike

# Windows drag spike, manual matrix (see docs/spikes/R2-windows-drag.md)
cargo run -p windows-drag-spike -- --interactive
```

```powershell
# Kotlin bindings (Windows DLL), then the JVM smoke test
./scripts/generate-bindings.ps1
cargo build -p portal-uniffi
# Follow spikes/uniffi-kotlin/README.md for the kotlinc/JNA invocation.
```

```powershell
# Android cross-build
$env:ANDROID_NDK_HOME = 'C:\path\to\android-ndk-r27c'
./scripts/build-android.ps1
```

```bash
# Linux/macOS equivalent, also used by CI
ANDROID_NDK_HOME=/path/to/android-ndk-r27c ./scripts/build-android.sh
```

Generated bindings (`bindings/kotlin/`), `jniLibs/`, and all build output are
ignored by Git.

## 11. File map

| Path | Role |
| --- | --- |
| `crates/portal-core/src/` | Protocol, identity, pairing, framing, transport, session, transfer, policy, handlers, rules, events, store |
| `crates/portal-core/migrations/0001_init.sql` | Schema v1, embedded by `store.rs` |
| `crates/portal-core/tests/phase0_smoke.rs` | End-to-end integration test across the core modules |
| `crates/portal-uniffi/src/lib.rs` | Kotlin-facing exports and result record |
| `crates/portal-uniffi/src/bin/uniffi-bindgen.rs` | Binding generator entry point |
| `crates/portal-relay/src/main.rs` | Phase 4 stub |
| `spikes/windows-drag/src/main.rs` | OLE drop target, synthetic `IDataObject`, interactive harness, mouse hook |
| `spikes/uniffi-kotlin/` | JVM smoke test for generated bindings |
| `apps/android/` | Overlay probe and Compose permission screen |
| `apps/windows/` | Tauri 2 scaffold and placeholder page |
| `scripts/` | Android cross-build and binding generation |
| `.github/workflows/ci.yml` | Format, clippy, tests, cross-build, bindings |
| `docs/` | Architecture, protocol, threat model, compatibility, phase report, spike reports |

## 12. Glossary

- **Noise `XXpsk3`** — a Noise handshake pattern with mutual static-key
  authentication and a pre-shared key mixed in at position 3.
- **PSK** — pre-shared key. Here, the 32-byte secret carried in the pairing QR.
- **SAS** — short authentication string; six digits both users compare.
- **OLE / `IDropTarget` / `CF_HDROP`** — Windows COM drag-and-drop interfaces and
  the clipboard format that carries dropped file paths.
- **UIPI** — User Interface Privilege Isolation; blocks lower-integrity
  processes from receiving certain messages and drops from higher-integrity
  ones.
- **UniFFI** — a tool that generates Kotlin (and other language) bindings from a
  Rust API.
- **FTS5** — SQLite's full-text search extension.
