# Changes from SquirrelDisk 2.7.0

This is a private macOS modification of Adileo Barone's SquirrelDisk, based on the local checkout at `1f13a14`. Work began on 26 December 2026 on `offline-macos`. The original AGPL-3.0-only license and Inter font notice are included.

| Area | Change |
| --- | --- |
| Identity | SquirrelDisk Offline, executable `squirreldisk-offline`, bundle ID `local.squirreldisk.offline`, separate preferences and local arm64 packaging. |
| Advertising | Removed sponsor selection, folder-based interest inference, statistics, image downloads, impression and click reporting, promotional assets and hourly refresh. |
| Integrations | Removed updates and self-replacement, SSH and remote agents, cloud setup, rclone, remote history and backup actions, external links, scan-sharing IPC, automatic CLI installation and publication workflows. |
| Storage | Use cached filesystem mount information, local disk checks and per-process macOS file policies. Skip unsupported locations. Keep duplicate fingerprints, scans and reviews in memory. Removed launch logging. |
| Cleanup | Replaced permanent deletion and secure erase with a review and single-use permission for native Trash. Added protected-path, tree snapshot and duplicate content checks. |
| Interface | Reflowed home, charts, Settings and tools. Kept dark and light themes, sound options, animations, live watching, charts and drill-down. Some new messages are English only. |
| Preview | Replaced external thumbnail generation with bounded in-process PNG, JPEG and GIF decoding. No Quick Look, video, RAW or HEIC thumbnail generation. Finder reveal remains available for local items. |
| Dependencies | Removed direct ureq, self-replace, ring, miniz_oxide, md-5, sha1, trash and sysinfo dependencies. Image decoding still uses compression libraries transitively. Limited features and updated affected lockfile entries after advisory checks. |
| Verification | Added offline regression fixtures, license checks, a consistent rustfmt profile, local packaging and the [test report](TEST_REPORT.md). |

The supported build target here is Apple Silicon macOS. No upstream signing identity, distribution service or updater is used.
