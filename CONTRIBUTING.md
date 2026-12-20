# Contributing

Thanks for helping out. Bug reports, ideas and pull requests are all welcome.

## Reporting a bug

Open an issue with the bug report form. Include your Windows version, the Taskscope version (Settings → About) and the steps that cause the bug.

## Making a change

1. Fork the repo and create a branch from `main`.
2. Make your change. Keep each pull request to one fix or feature.
3. Run the same checks as CI:

   ```powershell
   cargo fmt --check
   cargo clippy --all-targets -- -D warnings
   cargo test
   ```

4. Add a line to `CHANGELOG.md` under an `Unreleased` heading.
5. Open a pull request and describe what changed and how you tested it.

## Notes

- The crate versions in `Cargo.toml` are pinned on purpose. See the Build section of the README before upgrading them.
- Taskscope has its own name, icon and wording. Don't add Microsoft's logos, icons or text.
- Some tests read live system data, so run them on Windows.

## Releasing

Bump `version` in `Cargo.toml`, update `CHANGELOG.md`, then push a tag such as `v0.2.0`. The release workflow builds the installer and the portable zip and publishes a GitHub release.
