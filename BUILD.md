# Building on Apple Silicon

Run these commands at the Git root containing `Cargo.toml`. The verified environment used native arm64 Rust and Cargo 1.101.0, Apple Command Line Tools with SDK 27.3, rustfmt, Clippy, Bash, plutil, lipo and codesign. The bundle targets Apple Silicon only. No signing account, sudo or system-wide installation is needed.

## Offline rebuild on the build Mac

The original build Mac has a populated, ignored Cargo home under `target`. A fresh clone needs the cache setup described below. Keep it if you need offline rebuilds. A full `cargo clean` can remove that cache. For a different populated cache, use its location instead.

```sh
export CARGO_HOME="$PWD/target/cargo-home"
cargo fmt --all -- --check
cargo clippy --locked --offline --all-targets
cargo test --locked --offline
cargo build --release --locked --offline --target aarch64-apple-darwin
cargo tree --locked --offline --target aarch64-apple-darwin
```

On a new machine without cached dependencies, a separate connected setup step is needed. With the same Cargo home selected, run `cargo fetch --locked --target aarch64-apple-darwin` before the offline commands. Do not regenerate the lockfile for a rebuild.

## Bundle and verify

Use a fresh output directory to keep the delivered app intact.

```sh
out="$(mktemp -d "$PWD/target/bundle.XXXXXX")"
bin="target/aarch64-apple-darwin/release/squirreldisk-offline"
scripts/bundle-macos.sh "$bin" "$out"
app="$out/SquirrelDisk Offline.app"
plutil -lint "$app/Contents/Info.plist"
codesign --verify --deep --strict --verbose=2 "$app"
codesign -dvv "$app"
lipo -archs "$app/Contents/MacOS/squirreldisk-offline"
"$app/Contents/MacOS/squirreldisk-offline" scan "$PWD/assets" --top 5
```

With no arguments, `scripts/bundle-macos.sh` creates `dist/SquirrelDisk Offline.app` and refuses to replace an existing bundle. The script copies the icon and license notices, then signs locally without a timestamp service. It never installs, submits or uploads the result.

The local v2.7.0-offline.2 package uses `dist/v2.7.0-offline.2` as the second argument to preserve previous releases. The application reports the full version through `--version` and Settings. Finder uses numeric version 2.7.0 and build 2.7.2.

## Additional checks

These commands use separately installed Cargo tools and previously populated advisory databases. Offline checks use the dates in those snapshots. On a connected development machine, `cargo audit --db "$CARGO_HOME/advisory-db"` and `cargo deny --locked check` can refresh them.

```sh
cargo machete
cargo audit --no-fetch --db "$CARGO_HOME/advisory-db"
cargo deny --locked --offline check
```

Use a normal local macOS session for FSEvents. Restricted test runners can prevent event delivery. Two opt-in integration tests are excluded from the default suite. The first scans only the fixture below. The second **moves a generated text file into your Mac's Trash** and leaves it there.

```sh
fixture="$(mktemp -d "$PWD/target/fixture.XXXXXX")"
cp assets/icon/SquirrelDisk.icns "$fixture/sample.icns"
SD_TEST_SCAN="$fixture" cargo test --locked --offline cleanup::real -- --ignored
cargo test --locked --offline delete::tests::native_trash -- --ignored
```

See [TEST_REPORT.md](TEST_REPORT.md) for runtime checks. Cargo's offline flag only controls dependency access.
