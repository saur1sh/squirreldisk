# Privacy in SquirrelDisk Offline

## What runs locally

Disk discovery reads the cached macOS mount table. The scanner reads directory entries and filesystem metadata, including allocation and identity information. Duplicate discovery reads file contents. Image previews decode locally in memory. A final byte comparison reads the candidate and the retained file before a duplicate move. Optional filesystem watching updates the open scan.

The app has no sponsor catalogue, profiling, telemetry, crash uploader, online update check, remote account, SSH agent, cloud client, scan-sharing socket or background service. It initiates no intentional network requests. It does not install a command, Finder action or login item. The app has no built-in mechanism to receive future security fixes. Rebuild locally after reviewing changes.

## What remains after quit

The only routine app-owned preference file is

`~/Library/Application Support/SquirrelDisk Offline/settings.json`

It stores theme, language, sound, volume, shader effects, ring count, chart style, filesystem watching and cleanup stripes. Saving uses a temporary file in the same folder and a rename. A failed or interrupted save can leave a temporary preferences file. To reset preferences, quit the app and move its settings file out of that folder. The original SquirrelDisk preferences and caches are left alone.

Scan trees, folder choices, duplicate fingerprints, selection rules, previews and pending reviews stay in process memory. The app writes no scan history, launch log, credentials, identifiers or fingerprint database. Quitting ends the workers and watchers. Files you explicitly send to Trash remain there subject to macOS policy.

## Boundaries

The shipped application runs without App Sandbox. Code checks and sampled runtime observations provide evidence of offline operation. They do not enforce a system-wide network block. See the [test report](TEST_REPORT.md) for coverage and limits.

Choose locally stored files. The app rejects recognized network mounts, symlinks and cloud-only placeholders and disables dataless materialization and mount-trigger resolution for its process. A disk image can appear local even when its backing storage is remote. Files on a sync service can already be downloaded. Changes to those files may sync through other software.

macOS controls the file chooser, Finder, clipboard, permission records, crash diagnostics, swap and filesystem history. These and independent sync or backup services may retain information or communicate separately. Terminal history, captured output and screenshots are also outside the app's retention policy. Development tools may contact registries and advisory databases during setup. The built app runs without those tools.
