# Contribute to Shots

The document is for Rust developers who want to change Shots.

- **Language:** Shots is a native macOS app, written in Rust.
- **User interface:** [GPUI](https://gpui.rs) draws the windows on the GPU, and [GPUI Kit](https://github.com/longbridge/gpui-kit) supplies the components.
- **Exported images:** Core Graphics draws the copied and saved images.
- **Functions of macOS:** ScreenCaptureKit takes the pictures of the screen, and Vision recognizes the text.
- **Data:** The app keeps the settings in the user defaults of macOS.

## Build from source

You need [rustup](https://rustup.rs) and the Xcode Command Line Tools. `rust-toolchain.toml` selects the Rust version.

| Task | Command |
| --- | --- |
| Run the app | `cargo run --release` |
| Build `target/bundle/Shots.app` | `script/bundle` |
| Run the tests | `cargo test --workspace` |
| Run the linter | `cargo clippy --workspace --all-targets --all-features` |
| Check the format | `cargo fmt --all --check` |
| Render the images of the documentation | `cargo run --release --example screenshots --features fixtures -- docs/images` |
| Measure a capture of all displays | `cargo run --release --package shots_macos --example capture_time` |

- **Approval:** A build on your own Mac needs no approval.
- **Missing tools:** If the build fails with `xcrun: error: invalid active developer path`, run `xcode-select --install`.
- **Images of the documentation:** The example draws synthetic data, so the example needs no permission.
- **Log:** The terminal shows only errors by default. To see warnings also, set the environment variable `RUST_LOG=warn`.

With `cargo run`, the app has no bundle:

- **Permission:** macOS assigns the screen recording permission to your terminal app. Turn on the terminal app under **Screen & System Audio Recording**, and restart the terminal app.
- **Start at login:** The setting works only in `target/bundle/Shots.app`.
- **Several instances:** The app does not check whether another instance runs, so you can run your build next to the installed app.

## Source code

The workspace has three crates:

| Crate | Content | Rule |
| --- | --- | --- |
| `crates/shots_document` | The model of an annotated screenshot: geometry, annotations, history, drawing instructions, redaction, private text, joined pictures of long pages, and the `.shots` format | No `unsafe` code, and no dependency on macOS or GPUI |
| `crates/shots_macos` | All calls to macOS: capture, permission, shortcuts, menu bar, login item, image files, text outlines, and text recognition | All `unsafe` code of the workspace, and no dependency on GPUI |
| `crates/shots` | The app: selection, scroll capture, editor, pinned images, and settings | Calls to macOS only through `shots_macos` |

One set of drawing instructions creates the window and the exported image:

```mermaid
flowchart TD
    picture["The pixels of the screenshot"]
    state["The state: annotations, crop, and backdrop"]
    composer["composer.rs creates the drawing instructions"]
    painter["painter.rs draws the instructions with GPUI"]
    render["render.rs draws the instructions with Core Graphics"]
    window["The window of the editor"]
    output["A copied, saved, dragged, or pinned image"]
    picture --> composer
    state --> composer
    composer -- "compose: the original image stays below the covers" --> painter --> window
    composer -- "export: the image has no hidden pixels" --> render --> output
```

A scroll capture repeats one comparison for each picture:

```mermaid
flowchart TD
    capture["shots_macos takes a picture of the area"]
    compare["stitch.rs compares the picture with the last accepted picture"]
    position{"Is the position clear?"}
    join["stitch.rs adds the moved content to the image"]
    lost["The panel shows how to continue"]
    pause["scroll.rs waits for the rest of 100 ms"]
    finish["The image opens in the editor, or the app copies or saves the image"]
    capture --> compare --> position
    position -- Yes --> join --> pause
    position -- No --> lost --> pause
    pause -- "The user or a limit ends the capture" --> finish
    pause -- Otherwise --> capture
```

### Files

| Path | Content |
| --- | --- |
| `crates/shots_document/src/document.rs` | The annotations, the crop, the backdrop, and the history |
| `crates/shots_document/src/composer.rs` | The drawing instructions for the window, for an export, and for a copy without the hidden content |
| `crates/shots_document/src/redaction.rs` | The methods that hide a part of the image |
| `crates/shots_document/src/sensitive.rs` | The search for private text in a recognized line |
| `crates/shots_document/src/private_words.rs` | The search for the words of the user |
| `crates/shots_document/src/stitch.rs` | The joining of the pictures of a long page, with the measured limits of the comparison |
| `crates/shots_document/src/file.rs` | The `.shots` format |
| `crates/shots_macos/src/capture.rs` | The pictures of the displays, of a window, and of an area |
| `crates/shots_macos/src/recognition.rs` | The text recognition and the positions of private text |
| `crates/shots_macos/src/render.rs` | The drawing of the exported image |
| `crates/shots/src/capture.rs` | The commands for a capture, and the output of a new screenshot |
| `crates/shots/src/scroll.rs` | The repetition of a scroll capture and its warnings |
| `crates/shots/src/output.rs` | Files and the clipboard |
| `crates/shots/src/settings.rs` | The settings in the user defaults |
| `crates/shots/src/ui` | The windows: selection, editor, scroll panel, pinned image, settings, permission, and messages |
| `crates/shots/src/ui/components.rs` | The shared parts without an equivalent in GPUI Kit |
| `crates/shots/src/theme.rs` | The text sizes, and the change between the light and the dark colors |
| `crates/shots/assets/theme.json` | The colors of the components |
| `crates/shots/src/assets.rs` | The icons of the app |
| `crates/shots/src/windows.rs` | The creation of the windows and the root view of GPUI Kit |
| `crates/shots/src/fixtures.rs` | Synthetic screenshots for the tests and the images of the documentation |
| `resources/Info.plist` | The properties of the app bundle |
| `script/bundle` | Creates and signs the app bundle |
| `script/third-party-licenses` | Prints the licenses of all dependencies |
| `script/Apache-2.0.txt` | The license text for a dependency without a license file |
| `.github/workflows/ci.yml` | Checks each pull request and each commit on `develop` |
| `.github/workflows/build.yml` | Tests a commit, and builds the app bundle for `nightly.yml` and `release.yml` |
| `.github/workflows/nightly.yml` | Replaces the nightly build |
| `.github/workflows/release.yml` | Publishes a release |

### Rules for a change

- **Components of GPUI Kit:** Use a component of the library if the library has one for the role. For a component of the app, describe the reason in a comment.
- **One drawing for two renderers:** Add a new shape to the drawing instructions, not to a renderer. A test compares the pixels of the window and of the exported image.
- **No original pixels in an export:** An exported image must not contain the pixels below a redaction. Tests protect the rule.
- **No hidden content in a clean copy:** A copy without the hidden content must not contain original pixels below a redaction or outside the crop. Tests protect the rule.
- **One copy of the pixels:** The window and the document share the pixels of a screenshot. The history contains only the annotations, the crop, and the backdrop.
- **No silent gap in a long page:** If the position of a picture is not certain, `stitch.rs` must report the problem. Before you change a limit, measure the correct and the wrong positions again.
- **No private words in a log:** The `Debug` output of `PrivateWords` contains only the number of words.
- **A reason for each `unsafe` block:** Describe in a `SAFETY` comment why the call is correct.

## Components and dependencies

- **Components:** Build the window with the components of [GPUI Kit](https://gpui-kit.com). Create an own element only if GPUI Kit has no component with the function, and describe the reason in a comment.
- **Versions:** Keep each crate at its latest version. The command `cargo update --dry-run --verbose` lists the crates with a newer version.
- **Older versions:** If another crate needs an older version, write the reason above the entry in `Cargo.toml`.
- **Unused crates:** Remove each crate and each feature that the code does not use.

## Sign the app with your own certificate

By default, `script/bundle` creates an ad hoc signature, so macOS cannot recognize two builds as the same app.
Each build can need the screen recording permission again.

A certificate from your own keychain gives your builds the same identity on your own Mac:

1. Open **Keychain Access**, and select **Keychain Access** > **Certificate Assistant** > **Create a Certificate**.
2. Enter a name, such as `Shots Development`.
3. Select the identity type **Self Signed Root**.
4. Select the certificate type **Code Signing**.
5. Run the script with the name of the certificate:

   ```sh
   CODESIGN_IDENTITY="Shots Development" script/bundle
   ```

> [!CAUTION]
> Never add a certificate or its private key to the repository.

## Branches

| Branch | Content | Effect of each new commit |
| --- | --- | --- |
| `develop` | The latest state. `develop` is the default branch. | A workflow replaces the prerelease `nightly`. |
| `main` | The released state | A workflow publishes a release with a new tag. |

To submit a change:

1. Create a branch from `develop`.
2. Write the commit messages in the format of [Conventional Commits](https://www.conventionalcommits.org).
3. Open a pull request to `develop`.
4. After the check succeeds, merge the pull request with **Squash and merge** or **Rebase and merge**.

## Publish a release

1. Open a pull request from `develop` to `main`:

   ```sh
   gh pr create --base main --head develop --title "Release" --body ""
   ```

2. After the check succeeds, merge the pull request with **Create a merge commit**.

The release workflow then tests the commit, builds the app, and creates the tag and the release.

- **Format of the tag:** `vYYYY.MM.DD-N`, for example `v2026.12.28-1`
- **Date:** The date in Japan at the start of the workflow
- **Number:** `N` counts the releases of the date and starts at 1.

| Situation | Action |
| --- | --- |
| You want to build the same commit again. | Run `gh workflow run release.yml --ref main`. The release gets the next number. |
| You want to update the cask before the daily update of the [Homebrew tap](https://github.com/seijikohara/homebrew-tap). | Run `gh workflow run update.yml --repo seijikohara/homebrew-tap`. |
| The release workflow fails. | Correct the cause, and run the workflow again. A failed workflow publishes no release. |
| The nightly workflow fails. | Correct the cause, and run the workflow again. The previous nightly build stays available. |

## Protected branches and tags

[Rulesets](https://github.com/seijikohara/shots/rules) protect the branches and the release tags.
The rules apply to everyone, including administrators.

| Ruleset | Target | Rules |
| --- | --- | --- |
| `develop` | `develop` | No deletion and no force push. A change needs a pull request, a successful check, and a linear history. |
| `main` | `main` | No deletion and no force push. A change needs a pull request, a successful check, and a merge commit. |
| `release tags` | `v*` | Nobody can move or delete a tag. |

The tag `nightly` has no protection, because each nightly build moves the tag.

## Write the documents

The [document standard](https://github.com/seijikohara/homebrew-tap/blob/main/docs/document-standard.md) applies to all apps of the Homebrew tap.
The most important rules:

- **Sentences:** Write one fact in each sentence, in the active voice, with at most 25 words.
- **Nouns:** Repeat the noun instead of a demonstrative such as `this` or `those`.
- **Facts:** State measured values and conditions. Do not state an opinion or a guess.
- **Form:** Prefer a list or a table to a long explanation.
- **README:** Describe what the app does for its user. Technical elements belong in `CONTRIBUTING.md`.
