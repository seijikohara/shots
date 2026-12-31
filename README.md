<div align="center">

<img src="docs/images/icon.png" alt="Icon of Shots" width="112">

# Shots

**Take, annotate, and share screenshots on your Mac**

[![CI](https://github.com/seijikohara/shots/actions/workflows/ci.yml/badge.svg?branch=develop)](https://github.com/seijikohara/shots/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/seijikohara/shots?label=release)](https://github.com/seijikohara/shots/releases/latest)
[![License](https://img.shields.io/github/license/seijikohara/shots)](LICENSE)

[Install](#install) | [First steps](#first-steps) | [Performance](#performance) | [Limits](#limits) | [User guide](docs/guide.md) | [Contribute](CONTRIBUTING.md)

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/editor-dark.png">
  <img src="docs/images/editor-light.png" alt="The editor with an arrow, a text, a rectangle, two numbered steps, a highlight, and a stamp. Black covers hide six card numbers.">
</picture>

Shots is a screenshot app for Macs with Apple silicon.

- **Selection of an area or a window:** The screen freezes while you select an area or a window. A loupe shows each pixel, its color, and the size of the area.
- **Long pages:** Select an area, and scroll the page. Shots joins the content to one tall image.
- **Annotations:** Add arrows, lines, shapes, texts, numbered steps, stamps, highlights, and spotlights. Every annotation stays editable.
- **Visible annotations:** A white border and a drop shadow separate the annotations from the colors of the image.
- **Redaction:** Cover, pixelate, or blur private parts. Copied and saved images do not contain the original pixels.
- **Search for private text:** Shots finds email addresses, card numbers, passwords, and your own words. One command covers all results.
- **Text recognition:** Copy text from any place on the screen, such as a video or an error dialog.
- **Backdrops:** Put the screenshot on a gradient with space, round corners, and a shadow.
- **Output:** Copy the image, save the image, drag the image to another app, or pin the image above all windows.
- **No network access:** Shots contains no cloud service, no account, and no telemetry.

## Install

| Requirement | Value |
| --- | --- |
| Mac | Apple silicon. Shots does not support an Intel processor. |
| macOS | 14 or later. Development and tests use macOS 26, and earlier versions are untested. |

### Install with Homebrew

1. Run the command:

   ```sh
   brew install --cask seijikohara/tap/shots
   ```

2. [Approve the app](#approve-the-app).
3. [Allow the screen recording](#allow-the-screen-recording).

| Task | Command |
| --- | --- |
| Update the app | `brew upgrade --cask shots` |
| Remove the app | `brew uninstall --cask shots` |
| Remove the app and your settings | `brew uninstall --zap --cask shots` |
| Install the nightly build | `brew install --cask seijikohara/tap/shots@nightly` |
| Update the nightly build | `brew upgrade --cask shots@nightly` |

- **Release:** The cask contains a new release within one day.
- **Nightly build:** The build contains the latest commit of the `develop` branch. `brew upgrade` skips the build unless you name the cask, because the build has no version.
- **One cask:** You can install only one of the two casks at the same time.

### Install without Homebrew

1. Download a build:

   | Build | Content | Download |
   | --- | --- | --- |
   | Release | The latest release, from the `main` branch | [`Shots-arm64.zip`](https://github.com/seijikohara/shots/releases/latest/download/Shots-arm64.zip) |
   | Nightly | The latest commit of the `develop` branch | [`Shots-nightly-arm64.zip`](https://github.com/seijikohara/shots/releases/download/nightly/Shots-nightly-arm64.zip) |

2. Open the archive.
3. Move **Shots** to the **Applications** folder.
4. [Approve the app](#approve-the-app).
5. [Allow the screen recording](#allow-the-screen-recording).

> [!NOTE]
> Shots does not update itself. To update the app, repeat the steps.

### Approve the app

macOS blocks the first start of Shots, because Apple has not notarized the app.

- **Reason:** The notarization needs a paid Apple Developer account, which the project does not have.
- **Repetition:** macOS asks again after each update, because macOS cannot recognize two builds as the same app.

> [!IMPORTANT]
> Approve the app only if you trust the repository.

1. Open **Shots**. macOS shows a warning.
2. In the warning, select **Done**, not **Move to Trash**.
3. Open **System Settings** > **Privacy & Security**.
4. Under **Security**, select **Open Anyway** next to the message about Shots. The button disappears about one hour after step 1.
5. Enter your login password.

Apple describes the steps in [Safely open apps on your Mac](https://support.apple.com/en-us/102445).

### Allow the screen recording

macOS protects the content of the screen, so Shots needs one permission:

1. Open **Shots**. A window explains the permission.
2. Select **Open System Settings**.
3. Under **Screen & System Audio Recording**, turn on **Shots**.
4. Restart Shots.

- **Use of the permission:** Shots reads the screen only while you take a screenshot. Shots never records video or audio.
- **After an update:** macOS does not apply the permission to the updated build. The list shows Shots as allowed, but the captures fail.

To repair the permission after an update:

1. Under **Screen & System Audio Recording**, select **Shots**.
2. Remove the entry with the **−** button.
3. Allow the screen recording again.

### Verify the download

GitHub signs a record of the origin of each build.
Before you open the archive, run the command to make sure that the repository produced your download:

```sh
gh attestation verify Shots-arm64.zip --repo seijikohara/shots
```

- **Nightly build:** Use the name of the nightly archive, `Shots-nightly-arm64.zip`.
- **Error:** If the command reports an error, delete the archive, and download the archive again.

## First steps

Shots runs in the menu bar. The shortcuts work in every app:

| Goal | Action |
| --- | --- |
| Capture an area | Press <kbd>⌥⇧⌘4</kbd>, and drag. |
| Capture a window | Press <kbd>⌥⇧⌘4</kbd>, and click the window. |
| Capture the display that contains the pointer | Press <kbd>⌥⇧⌘3</kbd>. |
| Capture the same area again | Press <kbd>⌥⇧⌘5</kbd>. |
| Copy text from the screen | Press <kbd>⌥⇧⌘6</kbd>, and drag over the text. |
| Capture a long page | Select **Capture while you scroll** in the menu of Shots, drag over the page, and scroll. |
| Capture an open menu | Select **Capture in 5 s** in the menu of Shots, and open the menu. |

![The selection of an area with the loupe. Below the loupe are the size 1400 × 300 and the color #FFFFFF.](docs/images/area-dark.png)

The editor opens after a capture:

| Goal | Action |
| --- | --- |
| Draw an arrow | Drag on the image. |
| Bend an arrow | Drag the handle in the middle of the arrow. |
| Hide private text | Press <kbd>⇧⌘X</kbd>, and check the rest of the image. |
| Copy the image | Press <kbd>⌘C</kbd>. |
| Save the image | Press <kbd>⌘S</kbd>. |
| Send the image to another app | Drag **Drag image** to the app. |

The [user guide](docs/guide.md) explains all tools, the settings, and all keyboard shortcuts.

## Performance

| State | Measurement | Value |
| --- | --- | --- |
| In the menu bar after the start | Memory | 24 to 25 MB |
| In the menu bar after several screenshots | Memory | 31 to 42 MB |
| In the menu bar | CPU time in 11 min | 0.09 s |
| Selection of an area on three displays | Memory | 379 MB |
| Selection of an area on three displays | Time from the shortcut to the selection on all displays | 201 to 367 ms |
| Editor with a screenshot of 3840 × 2160 pixels | Memory | 166 MB |
| On the disk | Size of the app | 21 MB |

<details>
<summary>Conditions of the measurement</summary>

- **Build for the memory after the start, the CPU time, and the size:** A release build on December 31, 2026. The displays slept during the measurement.
- **Builds for the other values:** Release builds on December 29 and 30, 2026. The builds did not use the components of GPUI Kit.
- **Mac:** Apple M2 Pro with 32 GB of memory and macOS 26.7.5
- **Displays:** Two displays with 3840 × 2160 pixels and one display with 2560 × 1600 pixels
- **Memory:** The physical footprint that the command `footprint` reports
- **Time:** A script sent the key events of the shortcut four times. The first selection after the start took the longest time.
- **Values from the app:** The memory after the start, the CPU time, and the time to the selection
- **Values from a test program with the code of the app:** All other values

</details>

## Limits

### Private information

- **Detection of private text:** The text recognition can miss a word, so check the image before you share the image. Shots finds only [some types of text](docs/guide.md#find-private-text) and your own words.
- **Values on two lines:** Shots does not find a value that continues on the next line, because the search reads each line separately.
- **Pixelated text:** A program can calculate text from a pixelated or blurred area. Use **Cover** for text.
- **Editable documents:** A `.shots` file contains the original image, also below a redaction, so that you can change the redaction later. To share an editable document, [save a copy without the hidden content](docs/guide.md#share-an-editable-document).

### Long pages

- **Scrolling:** You scroll the page yourself, because Shots does not control other apps.
- **Size:** An image has at most 15,000 rows, because the graphics system of macOS supports at most 16,384. An image has at most 67 million pixels, which need 256 MB of memory.
- **Speed:** Shots loses the position if the content moves by more than half of the visible height between two pictures. The panel then shows how to continue.
- **Moving or translucent parts:** Videos, animations, floating buttons, and some translucent headers can also hide the position. The guide lists [all situations](docs/guide.md#solve-a-lost-position).
- **Equal rows:** If many rows look the same, the image can miss rows, because Shots finds the position by a comparison of the rows. Shots does not detect every gap.
- **Small scrolling part:** If the scrolling content uses less than one eighth of the height of the area, Shots can miss a large movement without a message. Select only the scrolling content.

### Other limits

- **Protected content:** macOS hides the windows of some apps, such as video players with copy protection. The area of a hidden window is black or missing.
- **Not included:** Shots does not record video and does not upload images.

## Prior art

| Project | Idea |
| --- | --- |
| [Skitch](https://en.wikipedia.org/wiki/Skitch) | A small number of annotation tools, tapered arrows, drop shadows, and an image that you drag to another app |
| macOS Screenshot | The shortcuts with the digits 3, 4, and 5, and the space key that moves the selected area |

Shots is an independent project and contains no code from the listed products.

## License

- **Shots:** [MIT license](LICENSE)
- **Dependencies:** The app contains the licenses in `Contents/Resources/ThirdPartyLicenses.txt`.
