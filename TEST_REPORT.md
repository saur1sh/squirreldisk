# SquirrelDisk Offline verification

## v2.7.0-offline.2

26 December 2026 · Apple Silicon · local code commit `69641e8` · branch `offline-macos`

### ScanRepo review

The [ScanRepo report](https://www.scanrepo.dev/scan/github/saur1sh/squirreldisk) reviewed `cd3373a` and returned 70/100 with 63 of 91 files covered. The findings referred to a Windows-only synthetic Chrome cache test, a protective list of paths forbidden for cleanup, and a reachability warning for two Rust modules declared by the application entry point. The cited lines did not demonstrate credential theft. The obsolete Windows cleanup rules and their tests have been removed. The new release keeps explicit protective path names and tests in source, so static tools may still flag those strings. The updated version has no fresh ScanRepo verdict.

A separate check exposed an actual content-access issue. We placed identical 128 KiB test files in an ordinary folder, synthetic SSH and AWS folders and a synthetic Chrome profile. The same temporary harness invoked the default duplicate finder on both revisions.

| Revision | Eligible files | Bytes read for hashing | Errors |
| --- | ---: | ---: | ---: |
| cd3373a | 4 | 524,288 | 0 |
| 69641e8 | 1 | 0 | 0 |

With only one eligible file, the finder had no candidate pair. The tracked regression tests also compare two eligible files and verify the expected bytes are read. See [protected files](PRIVACY.md#protected-files) for the scope and limits.

### Verification results

| Check | Result | Evidence |
| --- | --- | --- |
| Tests | Passed | 50 default tests, plus both opt-in tests. The native Trash test moved an additional generated text file and left it in Trash. Test roots resolve the macOS temporary directory alias before creating fixtures. |
| Sensitive data | Passed | Direct roots, nested paths, case variations, SQLite journals, hard-link aliases, protected parents, partial, sampled and full hashing, thumbnails, dimensions and both sides of duplicate verification. Eight focused tests passed again with `SQD_NO_BULK=1`. |
| UI and metadata | Passed | The signed CLI reported all five synthetic PNGs, 348,160 allocated bytes. A separate native UI harness with networking denied rendered nine screens and found just the two ordinary copies, initially unmarked. The isolated test home held only nine preferences in settings.json. |
| Runtime | Passed | LaunchServices opened the signed app with a fixture. 500 per-process lsof and pgrep samples in 117.2 seconds showed no IP sockets, listeners or children. The process quit with status 0. A separate network-denied run launched the GUI for 7.1 seconds and completed a CLI scan of 2 files, 139,264 allocated bytes. |
| Toolchain | Passed | Locked offline arm64 build, rustfmt, Clippy with nine warnings per target, dependency tree and cargo-machete. Cached RustSec snapshot from 24 December, 1,691 advisories and 324 dependencies, zero audit findings. Cargo-deny passed with multiple-version warnings. |
| Package | Passed | The 4.1 MB DMG passed checksum verification. Read-only mounting confirmed the Applications shortcut, an exact bundle comparison, arm64 architecture, strict ad-hoc signature validation and version `2.7.0-offline.2`. Numeric macOS version 2.7.0 and build 2.7.2. |
| Coverage limits | Untested | Packet-level DNS attribution, direct Finder double-click, physical external drives, live network mounts and actual cloud providers. Sampling can miss brief attempts. The application runs without App Sandbox or notarization. |

The local package is under `dist/v2.7.0-offline.2/`. SHA-256 digests for the verified files follow.

```text
d05a907837ed586877007c514403f6652d1bfe619ecea293ffec0d59a06f8d18  SquirrelDisk-Offline-v2.7.0-offline.2-arm64.dmg
5d3def436dc366102ee8c03ceb765cbbaaf576ffbd498ca68e192403b5989194  SquirrelDisk Offline.app/Contents/MacOS/squirreldisk-offline
```

## Historical results for the original offline build

26 December 2026 · Apple Silicon · macOS 27.3.1 · macOS SDK 27.3 · Rust and Cargo 1.101.0

The executable was built from local commit `1e5b4f0` on `offline-macos` after comparison with `main` at `1f13a14`. Documentation follows in a separate commit. Tests used disposable fixtures. No original app data was migrated or cleared.

### Delivered build

| Check | Result | Evidence |
| --- | --- | --- |
| Package | Passed | `dist/SquirrelDisk Offline.app`, version 2.7.0, thin arm64, ID `local.squirreldisk.offline`. Info.plist passed plutil. Icon, AGPL and Inter notices present. Existing output was refused. |
| Signature | Passed | Ad-hoc, no team or entitlements. Strict deep codesign verification passed at the delivered path. No notarization. |
| Launch | Passed | LaunchServices via `open -n -W` with a local folder, isolated HOME and TMPDIR. The app quit normally with status 0. |
| Manual interaction | Untested | No direct Finder double-click, interactive folder grant, full manual keyboard or localization sweep. Native UI automation timed out. See the separate rendering checks below. |

SHA-256 of `Contents/MacOS/squirreldisk-offline`

```text
7bba7321e0d91873da1a03a2df8d9e9320b3c9cad1ccfd37f4b688591a8bca5a
```

### Runtime privacy and access

| Check | Result | Evidence |
| --- | --- | --- |
| Code and imports | Passed | Reviewed startup, mount discovery, scanner, previews, duplicate handling, Trash and exit. No HTTP, remote, subprocess-launch or socket-sharing code path found in app source. Checked undefined Mach-O symbols for socket, connect, bind, listen, sendto, resolver, DNSService and URL session calls. No matching direct networking imports found. |
| Packaged process | Passed | With ordinary host networking available, sampled the final app PID using `lsof -nP -a -p PID -i` and `pgrep -P PID` through launch, fixture scan and idle. 500 samples over 118.5 seconds, zero observed IP sockets, listeners or children. No app process remained after quit. |
| Additional screens | Passed | A temporary native eframe harness used the same UI modules and drove state transitions in a separate test executable. Captured home, scan, Settings, treemap, drill-down, review, duplicates, PNG preview and cleanup. After correcting a hint overlap, repeated at 860 × 560 and 1050 × 720. Each run had 105 process samples over about 14 seconds with no observed IP sockets or children. Both copies initially unmarked. Review started unchecked with the action disabled. |
| Former hourly task | Passed | Removed sponsor and update jobs. Injected monotonic times at 4, 6, 3,599, 3,600, 3,601, 3,606 and 7,200 seconds into local disk refresh. This exercises the time boundary without a wall-clock hour of capture. |
| DNS and transient requests | Untested | No packet capture or per-query attribution of macOS resolver traffic. Polling can miss short-lived processes, sockets and unsuccessful attempts. System services were outside the PID checks. The results are not independent certification. |
| Disconnected operation | Passed | Ran the signed executable under a separate process profile with `(deny network*)`. CLI scan completed with 2 files in 2 nested folders, 139,264 allocated bytes. GUI launched with the fixture and quit normally after 7.2 seconds. No host network settings changed. |
| Retention | Passed | Isolated home started empty. After a chart preference change, only the nine allowlisted values appeared in the offline settings file, mode 0600. Rechecked during and after relaunch. No scan paths, launch logs, fingerprint files, sockets or links in the test home. No offline CLI link found in common local bin directories. |
| App Sandbox trial | Failed for unrestricted scanning | A separate experimental copy with App Sandbox and user-selected read/write access, without network entitlements, returned 0 files and 1 denial for an ungranted fixture. The delivered app preserves normal local access without App Sandbox. No OS-enforced runtime network block is claimed. |
| Sandbox grants and hardware | Untested | Interactive folder grants, full disk visibility, external media and Trash together in the experimental sandbox were not validated. Physical external disks, live network shares and real cloud-only providers were unavailable for end-to-end tests. |

### Scanning and cleanup

| Check | Result | Evidence |
| --- | --- | --- |
| Local data | Passed | Nested sizes, hard links, symlink loops, rescan, cancellation, live filesystem changes, drill-down and both charts. A separate successful `clonefile` fixture gave two files sharing 1,048,576 allocated bytes in the packaged report. The fallback metadata path passed the identity test with `SQD_NO_BULK=1`. |
| Skips | Passed | A forced read denial produced one skipped entry and one accessible file. Direct `/dev` scan refused. Tests covered excluded nested mount paths, case variations, the Data volume alias, synthetic mount flags and dataless flags. |
| Review | Passed | Read-only and empty operations, cancellation, simulated unavailable Trash, protected descendants, links, changed files, replacement and altered subtrees. |
| Duplicate safety | Passed | Tested hard-linked identities, a missing retained file and equal-length files with identical samples but different bytes. Exact comparison prevented the false match from being moved. |
| Native Trash | Passed | Opt-in integration test moved one generated `SquirrelDisk-Offline-test-<pid>.txt` using NSFileManager. The item was left in the Mac's Trash. No personal files were moved and Trash was never emptied. |
| Image preview | Passed | A small preview initially upscaled unnecessarily. After correction the regression test passed. The UI harness also rendered a 1024 × 1024 PNG. |

### Toolchain and dependency review

- **Failed on baseline** — 65 passed, 6 ignored and the original IPC socket test failed with permission denied in the restricted runner. The offline fork removes that service. The network-enabled upstream GUI was never launched against personal data.
- **Passed on fork** — `cargo fmt --all -- --check`, locked offline arm64 release build, target dependency tree and cargo-machete. Clippy completed with 10 application warnings and 11 including tests, mainly style and complexity suggestions.
- **Passed on fork** — 50 passed, 0 failed, 2 ignored by default. Both opt-in tests were exercised separately on disposable data. The restricted runner timed out on FSEvents. The native run passed with isolated home and temporary folders.
- **Failed initially, corrected** — the reduced lockfile had three serde_json vulnerabilities (RUSTSEC-2026-0650, 0649 and 0659), rustix and tokio warnings, and five yanked versions. Targeted updates covered serde_json 1.0.157, the serde family 1.0.230, pin-project-lite 0.2.19, clipboard-win 5.4.3, rustix 1.1.7, libc 0.2.192 and tokio 1.53.4. Added an explicit arm64 license policy after reviewing the initial deny failures.
- **Passed after updates** — RustSec refreshed on 26 December, database tip `bc59f0e1a` dated 24 December 2026. Final offline audit scanned 324 locked dependencies against 1,691 advisories with no findings. Cargo-deny passed advisories, bans, licenses and sources with multiple-version warnings for bitflags, block2, miniz_oxide, objc2, objc2-app-kit, objc2-foundation and syn.
- **Scope** — Cargo dependency downloads and advisory refreshes were development steps. No source or release was published. See [Build](BUILD.md) for repeatable checks and [Security](SECURITY.md) for remaining filesystem risks.
