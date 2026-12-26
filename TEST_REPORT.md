# SquirrelDisk Offline verification

26 December 2026 · Apple Silicon · macOS 27.3.1 · macOS SDK 27.3 · Rust and Cargo 1.101.0

The executable was built from local commit `1e5b4f0` on `offline-macos` after comparison with `main` at `1f13a14`. Documentation follows in a separate commit. Tests used disposable fixtures. No original app data was migrated or cleared.

## Delivered build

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

## Runtime privacy and access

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

## Scanning and cleanup

| Check | Result | Evidence |
| --- | --- | --- |
| Local data | Passed | Nested sizes, hard links, symlink loops, rescan, cancellation, live filesystem changes, drill-down and both charts. A separate successful `clonefile` fixture gave two files sharing 1,048,576 allocated bytes in the packaged report. The fallback metadata path passed the identity test with `SQD_NO_BULK=1`. |
| Skips | Passed | A forced read denial produced one skipped entry and one accessible file. Direct `/dev` scan refused. Tests covered excluded nested mount paths, case variations, the Data volume alias, synthetic mount flags and dataless flags. |
| Review | Passed | Read-only and empty operations, cancellation, simulated unavailable Trash, protected descendants, links, changed files, replacement and altered subtrees. |
| Duplicate safety | Passed | Tested hard-linked identities, a missing retained file and equal-length files with identical samples but different bytes. Exact comparison prevented the false match from being moved. |
| Native Trash | Passed | Opt-in integration test moved one generated `SquirrelDisk-Offline-test-<pid>.txt` using NSFileManager. The item was left in the Mac's Trash. No personal files were moved and Trash was never emptied. |
| Image preview | Passed | A small preview initially upscaled unnecessarily. After correction the regression test passed. The UI harness also rendered a 1024 × 1024 PNG. |

## Toolchain and dependency review

- **Failed on baseline** — 65 passed, 6 ignored and the original IPC socket test failed with permission denied in the restricted runner. The offline fork removes that service. The network-enabled upstream GUI was never launched against personal data.
- **Passed on fork** — `cargo fmt --all -- --check`, locked offline arm64 release build, target dependency tree and cargo-machete. Clippy completed with 10 application warnings and 11 including tests, mainly style and complexity suggestions.
- **Passed on fork** — 50 passed, 0 failed, 2 ignored by default. Both opt-in tests were exercised separately on disposable data. The restricted runner timed out on FSEvents. The native run passed with isolated home and temporary folders.
- **Failed initially, corrected** — the reduced lockfile had three serde_json vulnerabilities (RUSTSEC-2026-0650, 0649 and 0659), rustix and tokio warnings, and five yanked versions. Targeted updates covered serde_json 1.0.157, the serde family 1.0.230, pin-project-lite 0.2.19, clipboard-win 5.4.3, rustix 1.1.7, libc 0.2.192 and tokio 1.53.4. Added an explicit arm64 license policy after reviewing the initial deny failures.
- **Passed after updates** — RustSec refreshed on 26 December, database tip `bc59f0e1a` dated 24 December 2026. Final offline audit scanned 324 locked dependencies against 1,691 advisories with no findings. Cargo-deny passed advisories, bans, licenses and sources with multiple-version warnings for bitflags, block2, miniz_oxide, objc2, objc2-app-kit, objc2-foundation and syn.
- **Scope** — Cargo dependency downloads and advisory refreshes were development steps. No source or release was published. See [Build](BUILD.md) for repeatable checks and [Security](SECURITY.md) for remaining filesystem risks.
