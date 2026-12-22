# Building GZ Clean


You need [Rust](https://rustup.rs) (stable) on Windows.

```sh
git clone https://github.com/gz-tools/gz-clean
cd gz-clean
cargo build --release      # target\release\gz-clean.exe
cargo test
```

The UI is built with [Slint](https://slint.dev). Most of the code also builds on Linux, where it uses demo data for the Windows-only parts, so you can work on the interface there:

```sh
GZ_CLEAN_DEMO=1 cargo run           # demo programs and startup entries
GZ_CLEAN_DARK=1 cargo run           # force the dark theme
```

To test the MFT parser on Linux, build an NTFS image with `scripts/make-ntfs-image.sh` and run `GZ_NTFS_IMAGE=path/to/image cargo test`.

## Translations

UI strings use Slint's `@tr(...)`. The Spanish catalogue is `lang/es/LC_MESSAGES/gz-clean.po`, generated from `scripts/es.py`. `python3 scripts/extract-strings.py` lists any string that is missing a translation.

## Releases

1. Set the version in `Cargo.toml` and add its section to `CHANGELOG.md`: it becomes the text of the release.
2. Push a tag such as `v0.1.0`. The [release workflow](.github/workflows/release.yml) builds the portable `.exe` and the MSI (WiX 5), and publishes both with their SHA-256 checksums.

Installed copies update themselves from there, so the names of the files must not change.

## Project layout

```
src/scan/        MFT reader and fallback parallel walker
src/tree.rs      compact file tree
src/sunburst.rs  ring layout, hit testing, colours
src/cleaner.rs   cleanup categories
src/programs/    registry + Store listing, uninstall commands, leftovers
src/startup.rs   startup entries
src/dupes.rs     duplicate finder
src/app/         glue between the logic and the UI
ui/              Slint interface
```

## License

[MIT](LICENSE). Icons from [Lucide](https://lucide.dev) (ISC, see `ui/icons/LICENSE-lucide.txt`). Font [Gabarito](https://github.com/naipefoundry/gabarito) (SIL OFL 1.1, see `ui/fonts/LICENSE-gabarito.txt`).
