# SquirrelDisk Offline

A local disk usage viewer for Apple Silicon Macs, based on SquirrelDisk 2.7.0 by Adileo Barone. This private fork starts read-only. It has no advertising, profiling, online updates, remote scans or account setup.

## Open and explore

Open **dist/SquirrelDisk Offline.app** in Finder, or run `open "dist/SquirrelDisk Offline.app"` from this checkout. The local build is ad-hoc signed. It is intended for use on the build Mac.

1. Choose **A folder**, drop a downloaded folder into the window or click **Scan** beside a local disk. A small folder is a good first scan. macOS may ask for access. You can decline and choose a different folder.
2. Click a ring, tile or row to explore a folder. Use the breadcrumb to return. The gear opens **Settings**, where you can switch between Sunburst and Treemap, adjust depth, pick a theme or turn live watching and sound on or off.
3. Look for skipped entries when interpreting totals. Scan sizes reflect allocated space. Small files may share a row. Hard links, APFS clones and shared free space can make totals differ from Finder.

## Review before moving anything

**Find duplicates** compares files of at least 64 KiB in the places you choose. Full file hashing starts on. Sampling is optional and can group different files together. Inspect the paths and preview supported PNG, JPEG or GIF images. Mark copies manually or use **Auto-select** where available. Leave an independent copy unchecked. Every proposed duplicate move requires a fresh byte comparison.

**Free up space** identifies possible caches, logs and leftovers. Treat these as suggestions. Close any app using the data and check that you can replace what you select. You can also collect items from the chart.

Review the paths, sizes, skipped items and any retained copies. Selecting a folder includes its hidden contents. **Cancel** leaves the selection in place on disk. To proceed, tick the permission box for this review and click **Move to Trash**. The app cannot empty Trash. In Finder, open Trash and use **Put Back** where available to restore an item. Space estimates do not promise immediate free space.

## Optional command line

The executable is inside the app. No shell installation is required.

```sh
app="dist/SquirrelDisk Offline.app/Contents/MacOS/squirreldisk-offline"
"$app" scan ./assets --depth 2 --top 10
"$app" scan ./assets --json
```

Reports include local names and paths. Treat saved output as private.

## Project notes

Read [Privacy](PRIVACY.md), [Cleanup safeguards](SECURITY.md), [Changes from upstream](CHANGES.md), [Build instructions](BUILD.md) and [Test results](TEST_REPORT.md).

SquirrelDisk © Adileo Barone and contributors. This modified version retains the [GNU Affero General Public License, version 3 only](LICENSE). See the [Inter font notice](assets/fonts/LICENSE-Inter.txt).
