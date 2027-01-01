# Contributing

Bug reports and fixes are welcome.

## Reporting a bug

Open an issue with the font and the text that fail, if you can share them, and what typeport did with them. Security problems go through [SECURITY.md](SECURITY.md) instead, not a public issue.

## Making a change

```
python tools/build.py       # cargo build --release, and the library copied beside the Python package
cargo test --release
cargo clippy --release --all-targets -- -D warnings
```

The Python tests need `pytest` and the package on the path. In PowerShell:

```
$env:PYTHONPATH = "python"; python -m pytest -q
```

and `ruff check .` for the Python code.

The line breaking conformance test reads `auxiliary/LineBreakTest.txt` from the folder named by `TYPEPORT_UCD`, or `work/unicode`; without the file it reports that it did not run. Get the files of Unicode 18.0.0 from <https://www.unicode.org/Public/18.0.0/ucd/>.

`python tools/gen_unicode.py <folder>` rewrites `src/unicode_data.rs` from `LineBreak.txt`, `EastAsianWidth.txt`, `UnicodeData.txt` and `emoji/emoji-data.txt` in that folder.

GitHub Actions runs `ruff`, `clippy` and the tests (Windows and Ubuntu) on every push and pull request.

- Keep the Rust core free of third-party crates.
- A damaged font must give an error, never a panic: check every offset and count against the data.
- Add a line to [CHANGELOG.md](CHANGELOG.md) for anything a user would notice.

## License

By contributing, you agree that your contribution is licensed under the [MIT License](LICENSE).
