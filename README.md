<p align="center">
  <img src="assets/icon/icon-128.png" width="88" height="88" alt="">
</p>

<h1 align="center">SquirrelDisk Offline</h1>

<p align="center">
  See what's filling your Mac, compare duplicate files and review what goes to Trash.<br>
  <strong>Apple Silicon · Rust · No ads or telemetry · Works offline</strong>
</p>

<p align="center">
  <a href="https://github.com/saur1sh/squirreldisk/releases">Releases</a> ·
  <a href="#install-on-macos">Install</a> ·
  <a href="BUILD.md">Build from source</a> ·
  <a href="PRIVACY.md">Privacy</a> ·
  <a href="TEST_REPORT.md">Test results</a>
</p>

SquirrelDisk Offline is an independent macOS fork of [SquirrelDisk](https://github.com/adileo/squirreldisk) by Adileo Barone. Scans start **read-only**. You can explore a whole disk or a single folder without creating an account or connecting to the internet.

![Sunburst chart showing how folders share the space on a sample Mac startup disk](assets/screenshots/sunburst.png)

*The app's demo mode uses fictional folders and file sizes.*

## Install on macOS

The v2.7.0-offline.2 build runs on **Apple Silicon (arm64)**. Intel Macs are unsupported.

1. Open [Releases](https://github.com/saur1sh/squirreldisk/releases) and download the **arm64 DMG** from the release assets. If a binary is unavailable, [build from source](BUILD.md).
2. [Verify the download](#verify-the-download), then double-click the DMG in Finder.
3. Drag **SquirrelDisk Offline** onto the **Applications** shortcut.
4. Eject the mounted disk image and open **SquirrelDisk Offline** from Applications.

> [!IMPORTANT]
> The app is ad-hoc signed and has no Apple notarization. Gatekeeper may block a downloaded copy. You can [build it locally](BUILD.md) with Apple Command Line Tools and Rust. Updates are manual.

### Verify the download

In Terminal, type `shasum -a 256 ` with a trailing space, drag the downloaded DMG into the window and press Return. Compare the result with the checksum for that exact release. If it differs, discard the download.

The **v2.7.0-offline.2 arm64 DMG** (4.1 MB) has this SHA-256 checksum.

```text
d05a907837ed586877007c514403f6652d1bfe619ecea293ffec0d59a06f8d18
```

## Explore your disk

1. Choose **A folder**, drop a local folder into the window or click **Scan** beside a disk. If macOS denies access, you can choose a smaller folder.
2. Click a ring, rectangle or row to open a folder. Use the breadcrumb to go back. Press **⌘R** to rescan.
3. Open **Settings** to switch between **Sunburst** and **Treemap**, change the theme or turn live file watching and sound effects on or off.

The chart shows allocated space. Small files may share a row. Hard links and APFS clones can share storage, so adding individual file sizes can give a different total. Check for skipped entries before drawing conclusions about a disk.

## Find duplicates and review cleanup

**Find duplicates** compares files of at least 64 KiB across the folders you choose. Full file hashing is on by default. Optional sampling can group files that differ. Preview PNG, JPEG and GIF images, then select the copies you want to review. Leave at least one independent copy unchecked. The app compares each selected file byte for byte with a retained copy before moving it.

The disk chart can include sizes for protected files. Duplicate searches skip recognized credential stores, browser profiles and files with multiple hard links. [See what gets skipped](PRIVACY.md#protected-files).

**Free up space** suggests caches, logs and leftovers. You can also collect items directly from a chart. Nothing is preselected for removal.

- Check each path, including the copy you plan to keep. Selecting a folder includes its hidden contents.
- Tick the permission box for this review and click **Move to Trash**, or choose **Cancel** to leave the files in place.
- The app never empties Trash. To restore an item, open Trash in Finder and choose **Put Back** where available. Moving files to Trash may leave free space unchanged.

Keep a backup of important files. Identical contents can still serve different purposes in different projects. Read the [cleanup safeguards and limits](SECURITY.md) before a large cleanup.

## What stays on your Mac

The app processes scans, previews and duplicate comparisons locally. It keeps results and fingerprints in memory until you quit. Its only routine settings file is `~/Library/Application Support/SquirrelDisk Offline/settings.json`.

This fork removes advertising, profiling, telemetry, update checks, remote scanning and cloud integrations. The scanner skips recognized network mounts, symbolic links and cloud-only placeholders. Other software can still sync changes to downloaded files.

The app runs without App Sandbox. Offline operation relies on the application code. macOS does not enforce a network block for this build. See the [privacy notes](PRIVACY.md) and [verification report](TEST_REPORT.md) for details.

## Command line

The app includes a read-only reporting command. After installing in Applications, run these examples from a folder you want to inspect.

```sh
app="/Applications/SquirrelDisk Offline.app/Contents/MacOS/squirreldisk-offline"
"$app" scan . --depth 2 --top 10
"$app" scan . --json
```

No separate CLI installation is required. Reports include local names and paths. Review them before sharing.

## Project and license

[Changes from upstream](CHANGES.md) · [Build and test instructions](BUILD.md) · [Verification results](TEST_REPORT.md)

SquirrelDisk © Adileo Barone and contributors. This independent fork retains the [GNU Affero General Public License, version 3 only](LICENSE). See the [Inter font notice](assets/fonts/LICENSE-Inter.txt).
