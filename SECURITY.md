# Cleanup safeguards and limits

**Review every path. Keep a backup of important data.** Recommendations cannot determine whether a particular file matters to you.

## Authorization

Scans start with no deletion authority. Chart, cleanup and duplicate actions all use the same operation layer. Review prepares an in-memory selection. Only an enabled, confirmed, nonempty review can start a move. The permission is consumed by that operation and never saved. Nothing is selected for cleanup by default.

The app calls the native macOS Trash API. A failed move reports an error and has no permanent-delete fallback. Each item is handled separately. Cancelling a running batch stops pending work and cannot reverse earlier moves. An unavailable Trash, access error or changed file can produce partial results.

## What gets checked

- The scan and review compare device, inode, type and modification time. The review snapshots the selected subtree, including hidden entries, and checks identity, type, length, modification and change times again before the move. A large selection can take time and memory.
- Protections include system locations, home and volume roots, app bundles, known application libraries, Trash, `~/.ssh`, `~/.gnupg`, `~/.aws`, `~/.kube`, `~/.docker` and `~/Library/Keychains`. Private directory names are conservatively protected in other locations too. An unsafe descendant can block the entire selected parent. A protected file may still contribute to scan totals.
- Traversal checks for links, unsupported mounts and dataless files. A move is refused for unreadable snapshots, special files and subtrees crossing devices. Use an ordinary downloaded folder when a location is skipped. There is no automatic request for Full Disk Access.
- Duplicate hashes identify candidates. The operation requires an independently identified retained file outside the removal set, compares data bytes and rechecks both files. Another hard link to the same inode cannot serve as that independent copy. If a comparison fails, rescan.

## Content checks in v2.7.0-offline.2

Duplicate discovery filters protected entries during both bulk and fallback directory listing. Direct folder selection checks ancestor components. Before supplying a file to the hasher, preview decoder or byte comparator, the shared reader checks the path, requires a single link, validates the opened file against the initial device, inode and modification time, and checks the kernel-reported path. Failed checks stop the read. Cleanup checks protected paths throughout a selected subtree and validates the retained file separately.

The [ScanRepo review and regression results](TEST_REPORT.md#scanrepo-review) explain the findings for the earlier commit and the additional content checks. The rules depend on recognizable names and locations. They cannot detect every file containing secrets.

## Remaining risks

Byte equality covers the data stream. Names, extended attributes, resource forks, permissions and application references can differ. Deleting a duplicate path may still break a project. An independent inode on the same disk is vulnerable to the same disk failure.

Filesystem checks and the final path-based Trash call are separate operations. Another process can modify paths between them. Avoid cleanup in actively changing or untrusted directories. Local mount identification depends on kernel metadata and cannot establish the physical location of a virtual disk's backing files.

This build is locally ad-hoc signed, without notarization or App Sandbox. The signature supports local integrity checks. It conveys no upstream publisher identity. Keep normal macOS protections enabled. If you find a problem, stop cleanup and preserve a minimal reproduction using disposable files. Remove sensitive paths from any report.
