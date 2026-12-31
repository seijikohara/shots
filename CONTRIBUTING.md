# Contribute to Shots

This document is for Rust developers who want to change Shots.

## Build from source

You need [rustup](https://rustup.rs) and the Xcode Command Line Tools.
`rust-toolchain.toml` selects the Rust version.

| Task | Command |
| --- | --- |
| Run the app | `cargo run --release` |
| Build `target/bundle/Shots.app` | `script/bundle` |
| Run the tests | `cargo test --workspace` |
| Run the linter | `cargo clippy --workspace --all-targets --all-features` |
| Render the images of the documentation | `cargo run --release --example screenshots --features fixtures -- docs/images` |
| Measure a capture of all displays | `cargo run --release --package shots_macos --example capture_time` |

A build on your own Mac needs no approval.
If the build fails with `xcrun: error: invalid active developer path`, run `xcode-select --install`.

With `cargo run`, macOS assigns the screen recording permission to your terminal app.
Turn on the terminal app under **Screen & System Audio Recording**, and restart it.

## Source code

| Path | Content |
| --- | --- |
| `crates/shots_document` | The model of an annotated screenshot: geometry, annotations, history, drawing instructions, redaction, the joining of scrolled pictures, and the `.shots` format. It contains no `unsafe` code and does not depend on macOS or GPUI. |
| `crates/shots_macos` | All calls to macOS: capture, permission, shortcuts, menu bar, image files, text outlines, and text recognition. All `unsafe` code is in this crate. It does not depend on GPUI. |
| `crates/shots` | The app: selection, scroll capture, editor, pinned images, and settings |
| `script/bundle` | Creates and signs the app bundle |
| `.github/workflows/ci.yml` | Checks each pull request and each commit on `develop` |
| `.github/workflows/build.yml` | Tests a commit and builds the app bundle for the next two workflows |
| `.github/workflows/nightly.yml` | Replaces the nightly build |
| `.github/workflows/release.yml` | Publishes a release |

### Rules for a change

- **One drawing for two renderers:** `shots_document` converts the annotations to drawing instructions. GPUI draws them in the window, and Core Graphics draws them in the exported image. Add a new shape to the instructions, not to a renderer. A test compares the pixels of both results.
- **No original pixels in an export:** An exported image must not contain the pixels below a redaction. Tests protect this rule.
- **One copy of the pixels:** The window and the document share the pixels of a screenshot. The history contains only annotations.
- **A reason for each `unsafe` block:** Describe in a `SAFETY` comment why the call is correct.

## Sign the app with your own certificate

`script/bundle` creates an ad hoc signature by default.
macOS then cannot recognize a new build as the same app, so each build needs the screen recording permission again.
A certificate from your own keychain solves this problem on your own Mac:

1. Open **Keychain Access**, and select **Keychain Access** > **Certificate Assistant** > **Create a Certificate**.
2. Enter a name, such as `Shots Development`.
3. Select the identity type **Self Signed Root** and the certificate type **Code Signing**.
4. Run the script with the name of the certificate:

   ```sh
   CODESIGN_IDENTITY="Shots Development" script/bundle
   ```

Never add a certificate or its private key to the repository.

## Branches

| Branch | Content | A new commit publishes |
| --- | --- | --- |
| `develop` | The latest state. This is the default branch. | The prerelease `nightly`, which replaces the previous one |
| `main` | The released state | A release with a new tag |

To submit a change:

1. Create a branch from `develop`.
2. Use [Conventional Commits](https://www.conventionalcommits.org) for the commit messages.
3. Open a pull request to `develop`.
4. Merge the pull request with **Squash and merge** or **Rebase and merge** after the check succeeds.

## Publish a release

1. Open a pull request from `develop` to `main`:

   ```sh
   gh pr create --base main --head develop --title "Release" --body ""
   ```

2. Merge the pull request with **Create a merge commit** after the check succeeds.

The release workflow then tests the commit, builds the app, and creates the tag and the release.
The tag has the format `vYYYY.MM.DD-N`, for example `v2026.12.28-1`.
The date is the date in Japan. `N` counts the releases of that day and starts at 1.

To build the same commit again, run `gh workflow run release.yml --ref main`.
The new release gets the next number.

The [Homebrew tap](https://github.com/seijikohara/homebrew-tap) looks for a new release once a day.
To update the cask immediately, run `gh workflow run update.yml --repo seijikohara/homebrew-tap`.

If the release workflow fails, no release appears. Correct the cause, and run the workflow again.
If the nightly workflow fails, the previous nightly build stays available.

## Protected branches and tags

[Rulesets](https://github.com/seijikohara/shots/rules) protect the branches and the release tags.
They apply to everyone, including administrators.

| Ruleset | Target | Rules |
| --- | --- | --- |
| `develop` | `develop` | No deletion and no force push. Changes need a pull request, a successful check, and a linear history. |
| `main` | `main` | No deletion and no force push. Changes need a pull request, a successful check, and a merge commit. |
| `release tags` | `v*` | A tag cannot move, and nobody can delete it. |

The tag `nightly` has no protection, because it moves with each nightly build.
