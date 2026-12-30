`src/` and `include/` of https://github.com/dkaraush/tinyasr at commit
`c2e03f26442ab2e4b9e14c3919a85eede2f86d84` (Apache-2.0, see LICENSE).
Changes:
- `Options::keep_last_mark` (`src/lib.rs`, `src/session.rs`): skips a second full pass at the end of a dictation.
- `Cargo.toml`: no `readme` line.

Do not swap in crates.io `tinyasr` 0.1.0: it is older code, published under the GPL.
