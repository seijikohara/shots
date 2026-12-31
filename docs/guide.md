# Use Shots

This guide is for people who installed Shots.
For the installation, read the [README](../README.md#install).

- [Take a screenshot](#take-a-screenshot)
- [Annotate the screenshot](#annotate-the-screenshot)
- [Hide private information](#hide-private-information)
- [Copy, save, and share](#copy-save-and-share)
- [Change the settings](#change-the-settings)
- [Solve a problem](#solve-a-problem)
- [Keyboard shortcuts](#keyboard-shortcuts)

## Take a screenshot

Shots has an icon in the menu bar. Its menu contains all commands for a capture.
The shortcuts work in every app:

| Command | Shortcut | Result |
| --- | --- | --- |
| **Capture area or window** | <kbd>⌥⇧⌘4</kbd> | The part that you select |
| **Capture display** | <kbd>⌥⇧⌘3</kbd> | The whole display with the pointer |
| **Capture last area** | <kbd>⌥⇧⌘5</kbd> | The same area as the last time |
| **Copy text from the screen** | <kbd>⌥⇧⌘6</kbd> | The text in the area, on the clipboard |
| **Capture while you scroll** | None | [One tall image](#capture-a-long-page) of the content that you scroll |
| **Capture in 5 s** | None | A countdown, then the selection of an area |

### Select an area or a window

The screen freezes during the selection, so a menu, a tooltip, or a video keeps its state.

![The selection of an area with the loupe](images/area-dark.png)

| Goal | Action |
| --- | --- |
| Select an area | Drag |
| Select a square | Hold <kbd>⇧</kbd> while you drag |
| Move the area | Hold <kbd>Space</kbd> while you drag |
| Select a window | Click the window. The image contains only this window, also if another one covers it. It shows the content at the time of the click. |
| Select the whole display | Press <kbd>Return</kbd> |
| Copy the color of a pixel | Point to the pixel, and press <kbd>C</kbd> |
| Cancel | Press <kbd>Esc</kbd>, or click with the right button |

The loupe shows the enlarged pixels around the pointer.
Below the loupe, you see the position or the size of the area in pixels, and the color.

### Capture a long page

1. Select **Capture while you scroll** in the menu of Shots.
2. Drag over the content that scrolls. For a whole window, click the window.
3. Scroll down slowly. A panel near the area shows the height of the image.
4. Click **Done**, or select the command again. To discard the image, click **Cancel**.

You can set a shortcut for the command in the [settings](#change-the-settings).

Parts that do not move, such as a header, a footer, or a scrollbar, occur only once in the image.
A header or a footer can be translucent if it blurs the content below it and covers at most a quarter of the height.

If the panel shows **Position lost**, the panel also shows the solution:

- **Scroll back slowly:** Scroll back until the panel shows the height again. Then continue.
- **Select a larger area:** The content repeats, or the area shows almost no content. Click **Cancel**, and start again with a larger area.

Shots loses the position in some situations:

| Situation | Solution |
| --- | --- |
| Between two pictures, the content moves by more than half of the visible height | Scroll more slowly |
| The content repeats exactly, such as empty rows of a table | Select a larger area that contains other content |
| The area contains almost no content, such as a gap that is higher than the area | Select a larger area |
| An animation, a video, a floating button, or a highlight below the pointer changes the content | Select an area without the part |
| A translucent header or footer shows sharp content, or it covers more than a quarter of the height | Select an area without the part |

Shots stops in other situations. A message shows the reason:

| Situation | Solution |
| --- | --- |
| The image has 15,000 rows or 67 million pixels | Continue with a second capture |
| The image does not become longer for 60 s | Start again |
| macOS does not list Shots, so Shots cannot exclude its own windows from the image | Start again |

- **Header and footer:** The visible height does not include a header or a footer that stays.
- **Incomplete image:** If the capture ends without a clear position, the image ends at the last clear position. A message shows the reason.
- **Failed output:** If the settings select **Copy** or **Save** and the output fails, the image opens in the editor. A message shows the reason.
- **Equal rows:** On a page with many equal rows, such as a log, the image can miss rows after a fast movement. A message shows that rows can be missing. Shots does not detect every gap, so scroll slowly, and check the image.
- **Small scrolling part:** If the scrolling content uses less than one eighth of the height of the area, Shots can miss a fast movement without a message. Select only the scrolling content.
- **Direction:** The image starts at the first position. If you scroll up, the image does not become longer.
- **Windows of Shots:** The image never contains a window of Shots.

### Open an existing image

- To open a file, select **Open…** in the menu. Shots reads PNG, JPEG, HEIC, and TIFF images, and its own documents.
- To open the image on the clipboard, select **New from Clipboard**.

Shots never overwrites the image that you opened. **Save** creates a new file.

## Annotate the screenshot

Select a tool on the left side or with its key.
The bar at the top shows the options of the tool, such as the color and the size.

| Tool | Key | Use |
| --- | --- | --- |
| Select | <kbd>V</kbd> | Change, move, or remove annotations |
| Arrow | <kbd>A</kbd> | Drag from the tail to the head |
| Line | <kbd>L</kbd> | Drag |
| Rectangle | <kbd>R</kbd> | Drag. The options contain a fill and round corners. |
| Ellipse | <kbd>O</kbd> | Drag |
| Pen | <kbd>P</kbd> | Draw a free line |
| Highlighter | <kbd>H</kbd> | Draw over a text. The text stays readable. |
| Text | <kbd>T</kbd> | Click, and write. <kbd>⌘Return</kbd> or <kbd>Esc</kbd> finishes the text. |
| Number | <kbd>N</kbd> | Click for each step. The number increases by one. |
| Stamp | <kbd>S</kbd> | Click to add a symbol, such as a check mark |
| Spotlight | <kbd>F</kbd> | Drag over the important part. The rest becomes dark. |
| Redact | <kbd>X</kbd> | Drag over [private information](#hide-private-information) |
| Crop | <kbd>C</kbd> | Drag, and press <kbd>Return</kbd> |
| Backdrop | <kbd>B</kbd> | Put the image on a color or a gradient |

A white border and a drop shadow separate the annotations from the image.
To remove one of them, click **White border** or **Shadow** in the bar at the top.
A highlighter, a spotlight, and a redaction have no border and no shadow.

### Change an annotation

Every annotation stays editable. You can change it at any time:

- To select an annotation, click it with the **Select** tool. A new annotation is already selected, except a line of the **Pen** or the **Highlighter**.
- To select several annotations, hold <kbd>⇧</kbd> and click them, or drag around them.
- To move the selection, drag it or press the arrow keys. With <kbd>⇧</kbd>, an arrow key moves it by 10 pixels.
- To change the size, drag a handle. With <kbd>⇧</kbd>, a shape becomes a square or a circle, and a line snaps to an angle.
- To bend an arrow, drag the handle in its middle.
- To change a text, double-click it.
- To change the color or the size, select another value in the bar at the top.

<kbd>⌘Z</kbd> reverses each change. The number of steps has no limit.

### Crop the image

A crop hides the outer part of the image, but it does not delete the part in the editor.
To change the crop later, select the **Crop** tool again.
To remove the crop, click **Whole image** and press <kbd>Return</kbd>.
Copied and saved images contain only the visible part.
If you copy or save the image before you press <kbd>Return</kbd>, Shots applies the crop first.

### Add a backdrop

A backdrop makes a screenshot ready for a presentation or a website.
Select a color or a gradient, the space around the image, round corners, and the shadow.

![A screenshot on a gradient](images/backdrop-light.png)

## Hide private information

Drag over the information with the **Redact** tool, and select a method:

| Method | Result | Use |
| --- | --- | --- |
| **Cover** | A solid area with the selected color | Every text |
| **Pixelate** | Large blocks of color | Faces and pictures |
| **Blur** | A soft area | Faces and pictures |

Copied and saved images do not contain the original pixels.

> [!WARNING]
> Use only **Cover** for text.
> The colors of a pixelated or blurred area depend on the text below it.
> A program can compare these colors with those of known letters and calculate the text.

To find private text automatically, press <kbd>⇧⌘X</kbd> or click **Find private text**.
Shots reads the image on your Mac and covers these types of text:

- Email addresses, except `git@github.com`, `git@gitlab.com`, and `git@bitbucket.org`
- Payment card numbers and bank account numbers (IBAN)
- Telephone numbers
- IP addresses and MAC addresses
- Passwords, keys, and tokens, also in a URL
- The private words from the [settings](#change-the-settings)

Shots reads each line of text separately.
Shots cannot find a value that continues on the next line, such as a long token or a bank account number.

Text recognition can miss a word. Check the rest of the image before you share it.
To remove a wrong redaction, select it and press <kbd>⌫</kbd>.
A second search adds covers only for text that has no cover.

> [!WARNING]
> A `.shots` document contains the original image without redactions.
> Share a PNG, JPEG, HEIC, or PDF file, or [a copy without the hidden content](#share-an-editable-document).

## Copy, save, and share

| Goal | Action |
| --- | --- |
| Copy the image | Press <kbd>⇧⌘C</kbd>, or click **Copy** |
| Save the image | Press <kbd>⌘S</kbd>, or click **Save**. The settings contain the folder and the format. |
| Save with another name or format | Press <kbd>⇧⌘S</kbd>. The extension of the name selects the format: `.png`, `.jpg`, `.heic`, or `.pdf`. Without one of them, Shots adds the format from the settings. |
| Send the image to another app | Drag **Drag image** in the lower right corner to the app |
| Edit the annotations another day | Press <kbd>⌥⌘S</kbd>. Shots saves a `.shots` document. |
| Share the annotations without the hidden parts | Press <kbd>⌥⇧⌘S</kbd>. Shots saves [a copy without the hidden content](#share-an-editable-document). |
| Keep the image visible | Press <kbd>⌘P</kbd>. The image stays above all windows. |
| Copy the text of the image | Press <kbd>⌥⌘C</kbd>. The result contains no text from a redaction or from outside the crop. |

Shots asks you before it closes a window with unsaved changes, also when you quit the app.
A crop that you did not confirm is not a change. If you select **Save**, Shots applies it first.
After you copy the image, the window closes without a question.
A window with a `.shots` document still asks you, because its file does not contain the new changes.

A pinned image has no window frame:

- To move the image, drag it.
- To change its size, scroll.
- To close the image, double-click it.

### Share an editable document

To share a `.shots` document without its hidden parts, press <kbd>⌥⇧⌘S</kbd>.
You can also select **File** > **Save a Copy without the Hidden Content…**.

| Part | In the copy |
| --- | --- |
| Redactions | A part of the image. Nobody can remove them. |
| Image outside the crop | Missing |
| Annotations fully outside the crop and the background | Missing, also if their shadow is visible |
| Other annotations | Editable. An annotation at the edge of the crop is complete, also its hidden part. For a text at the edge, a message mentions the hidden part. |

The copy does not replace the open document.
The open document keeps the original image.

## Change the settings

To open the settings, select **Settings…** in the menu of Shots or press <kbd>⌘,</kbd> in a window.
If the display is too small for all settings, scroll in the window.

| Setting | Values | Effect |
| --- | --- | --- |
| Shortcuts | One for each command | Click the shortcut, and press the new keys. <kbd>⌫</kbd> removes the shortcut. |
| After a capture | **Open the editor**, Copy, Save | What happens with a new screenshot |
| Delay of a timed capture | 3 s, **5 s**, 10 s | The time before the selection starts |
| Sound | **On**, Off | A sound confirms each capture |
| Save to | **Desktop** | The folder for saved images |
| File format | **PNG**, JPEG, HEIC, PDF | The format of saved and dragged images |
| Resolution | **All pixels**, 1x | With **1x**, an image from a Retina display has half the width and half the height |
| Private words | **No words** | [**Find private text**](#hide-private-information) also covers the words in the list. Write a word, and press <kbd>↩</kbd>. |
| Start at login | On, **Off** | macOS starts Shots when you log in |

Bold values are the defaults.

The search for private words follows five rules:

- **Match:** Shots ignores the difference between `ACME`, `acme`, and `ＡＣＭＥ`.
- **Spaces:** Shots ignores missing and additional spaces. The private word `Blue Heron` also covers `BlueHeron`.
- **Longer words:** The private word `Falcon` also covers a part of `Falconry`.
- **Several words:** An entry can contain spaces. In the image, all its words must be on one line.
- **Storage:** The words stay in the settings on your Mac.

While **Start at login** is on, the System Settings list Shots in the login items.
If you remove it there, the setting changes to **Off**.
macOS asks for a new [approval](../README.md#approve-the-app) after each update.
Start the app once after an update and approve it, so that it can start at the next login.

### Use the shortcuts of macOS

macOS uses <kbd>⇧⌘3</kbd>, <kbd>⇧⌘4</kbd>, and <kbd>⇧⌘5</kbd> for its own screenshots.
To use them for Shots:

1. Open **System Settings** > **Keyboard** > **Keyboard Shortcuts** > **Screenshots**.
2. Turn off the shortcuts of macOS.
3. Set the shortcuts in the settings of Shots.

## Solve a problem

| Problem | Cause and solution |
| --- | --- |
| A window says that Shots needs access to the screen | macOS has no permission for this build. An update can cause this problem. [Repair the permission](../README.md#allow-the-screen-recording). |
| A shortcut does nothing | Another app uses the same shortcut. Set another one in the settings. |
| The icon is not in the menu bar | The menu bar has too little space. Close another app, or open Shots again to see the settings. |
| A window is black in the screenshot | The app protects its content. Shots cannot change this behavior. |
| The image of a long page is incomplete | The message contains the reason. Read [Capture a long page](#capture-a-long-page). |
| A menu closes before the capture | Use **Capture in 5 s**, and open the menu during the countdown. |

If the solution does not help, [open an issue](https://github.com/seijikohara/shots/issues).

## Keyboard shortcuts

The [first table](#take-a-screenshot) contains the shortcuts that work in every app.
The [table of the tools](#annotate-the-screenshot) contains the keys of the tools.
The editor also has these shortcuts:

| Keys | Action |
| --- | --- |
| <kbd>⌘Z</kbd> <kbd>⇧⌘Z</kbd> | Reverse or repeat a change |
| <kbd>⌘C</kbd> | Copy the image. With the **Select** tool, copy the selected annotations. |
| <kbd>⇧⌘C</kbd> | Copy the image |
| <kbd>⌥⌘C</kbd> | Copy the text of the image |
| <kbd>⌘V</kbd> | Paste the copied annotations, also in another window |
| <kbd>⌘D</kbd> | Duplicate the selection |
| <kbd>⌘A</kbd> | Select all annotations |
| <kbd>⌫</kbd> | Remove the selection |
| <kbd>←</kbd> <kbd>→</kbd> <kbd>↑</kbd> <kbd>↓</kbd> | Move the selection by 1 pixel, or by 10 pixels with <kbd>⇧</kbd> |
| <kbd>⇧⌘]</kbd> <kbd>⇧⌘[</kbd> | Move the selection to the front or to the back |
| <kbd>⇧⌘X</kbd> | Find and redact private text |
| <kbd>⌘S</kbd> | Save the image |
| <kbd>⇧⌘S</kbd> | Save the image with another name |
| <kbd>⌥⌘S</kbd> | Save an editable document |
| <kbd>⌥⇧⌘S</kbd> | Save a copy without the hidden content |
| <kbd>⌘P</kbd> | Pin the image above all windows |
| <kbd>⌘+</kbd> <kbd>⌘−</kbd> | Zoom in or out |
| <kbd>⌘9</kbd> <kbd>⌘0</kbd> | Show the whole image, or show its original size |
| <kbd>⌘N</kbd> <kbd>⌘O</kbd> | Open the image on the clipboard, or open a file |
| <kbd>⌘,</kbd> | Show the settings |
| <kbd>⌘W</kbd> | Close the window |
| <kbd>Esc</kbd> | End the current action, then remove the selection |
