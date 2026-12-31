# Use Shots

The guide is for people who installed Shots. For the installation, read the [README](../README.md#install).

- [Take a screenshot](#take-a-screenshot)
- [Annotate the screenshot](#annotate-the-screenshot)
- [Hide private information](#hide-private-information)
- [Copy, save, and share](#copy-save-and-share)
- [Change the settings](#change-the-settings)
- [Solve a problem](#solve-a-problem)
- [Keyboard shortcuts](#keyboard-shortcuts)

## Take a screenshot

Shots has an icon in the menu bar. The menu contains all commands for a capture, and the shortcuts work in every app:

| Command | Shortcut | Result |
| --- | --- | --- |
| **Capture area or window** | <kbd>⌥⇧⌘4</kbd> | The part that you select |
| **Capture display** | <kbd>⌥⇧⌘3</kbd> | The whole display that contains the pointer |
| **Capture last area** | <kbd>⌥⇧⌘5</kbd> | The same area as the last time |
| **Copy text from the screen** | <kbd>⌥⇧⌘6</kbd> | The text in the area, on the clipboard |
| **Capture while you scroll** | None | [One tall image](#capture-a-long-page) of the content that you scroll |
| **Capture in 5 s** | None | A countdown, then the selection of an area |

- **Pointer:** The image does not contain the pointer.
- **Missing last area:** **Capture last area** starts the selection of an area if no last area exists or if the display does not contain the area.
- **Countdown:** The remaining seconds appear next to the icon in the menu bar. The [settings](#change-the-settings) contain the length of the countdown.

### Select an area or a window

The screen freezes during the selection, so a menu, a tooltip, or a video keeps its state.

![The selection of an area with the loupe. Below the loupe are the size 1400 × 300 and the color #FFFFFF.](images/area-dark.png)

| Goal | Action |
| --- | --- |
| Select an area | Drag. |
| Select a square | Hold <kbd>⇧</kbd> while you drag. |
| Move the area | Hold <kbd>Space</kbd> while you drag. |
| Select a window | Click the window. |
| Select the whole display | Press <kbd>Return</kbd>. |
| Copy the color of a pixel | Point to the pixel, and press <kbd>C</kbd>. |
| Cancel | Press <kbd>Esc</kbd>, or click with the right button. |

- **Image of a window:** The image contains only the selected window, also if another window covers a part. The image shows the content at the time of the click.
- **Loupe:** The loupe shows the enlarged pixels around the pointer. Below the loupe, you see the color, and the position of the pointer or the size of the area in pixels.

### Capture a long page

1. Select **Capture while you scroll** in the menu of Shots.
2. Drag over the content that scrolls. For a whole window, click the window.
3. Scroll down slowly. A panel near the area shows the height of the image.
4. Click **Done**, or select the command again.

- **Cancel:** To discard the image, click **Cancel** in the panel.
- **Shortcut:** You can set a shortcut for the command in the [settings](#change-the-settings).
- **Direction:** The image starts at the first position. If you scroll up, the image does not become longer.
- **Fixed parts:** A header, a footer, a side bar, or a scrollbar that does not move occurs only once in the image.
- **Translucent parts:** A header or a footer can be translucent if two conditions are true. The header or the footer blurs the content below, and covers at most a quarter of the height.
- **Windows of Shots:** The image never contains a window of Shots.

#### Solve a lost position

Shots finds the position of each picture by a comparison with the last one. If the position is not clear, the panel shows **Position lost** and the solution:

| Text in the panel | Action |
| --- | --- |
| **Scroll back slowly** | Scroll back until the panel shows the height again. Then continue. |
| **Select a larger area** | Click **Cancel**, and start again with a larger area. |

Shots loses the position in the following situations:

| Situation | Solution |
| --- | --- |
| Between two pictures, the content moves by more than half of the visible height. | Scroll more slowly. |
| The content repeats exactly, such as empty rows of a table. | Select a larger area that contains other content. |
| The area contains almost no content, such as a gap that is higher than the area. | Select a larger area. |
| A video, a large animation, or a floating button changes the content. | Select an area without the changing part. |
| The item below the pointer gets a strong highlight. | Move the pointer to a part without a highlight. |
| A translucent header or footer shows sharp content, or covers more than a quarter of the height. | Select an area without the header or the footer. |

The visible height does not include a header or a footer that stays.

#### Continue after the end of a capture

Shots can end a capture before you click **Done**. A message shows the reason:

| Situation | Result | Solution |
| --- | --- | --- |
| The image has 15,000 rows or 67 million pixels. | Shots keeps the image. | Continue with a second capture. |
| The image does not become longer for 60 s. | Shots keeps the image. | Start again. |
| macOS does not provide the next picture. | Shots keeps the image. | Start again. |
| macOS does not list Shots, so Shots cannot exclude its own windows from the image. | Shots creates no image. | Start again. |

If the settings select **Copy** or **Save** and the output fails, the image opens in the editor:

- A message shows the reason.
- The editor asks before the window closes, because no other copy of the image exists.

#### Check the image of a long page

> [!IMPORTANT]
> Shots does not detect every error in the image of a long page. Scroll slowly, and check the image.

- **Unclear end:** If you end the capture without a clear position, the image ends at the last clear position. A message shows the reason.
- **Equal rows:** On a page with many equal rows, such as a log or a form, the image can miss rows after a large movement. If Shots detects the repetition, a message shows that rows can be missing.
- **Small scrolling part:** If the scrolling content uses less than one eighth of the height of the area, Shots can miss a large movement without a message. Select only the scrolling content.
- **Side bar with icons:** A fixed side bar that contains only icons can appear incorrectly in the image. Select an area without the side bar.
- **Large video:** A video that covers a quarter of the height or more can make the image longer without a scroll. Select an area without the video.

### Open an existing image

| Goal | Action |
| --- | --- |
| Open a file | Select **Open…** in the menu, press <kbd>⌘O</kbd> in a window, or drag the file to the editor. |
| Open the image on the clipboard | Select **New from Clipboard** in the menu, or press <kbd>⌘N</kbd> in a window. |

- **Formats:** Shots reads PNG, JPEG, HEIC, and TIFF images, and its own `.shots` documents.
- **Original file:** **Save** does not replace the image that you opened. The command creates another file.

## Annotate the screenshot

Select a tool on the left side or with its key. The bar at the top shows the options of the tool, such as the color and the size.

| Tool | Key | Use |
| --- | --- | --- |
| Select | <kbd>V</kbd> | Change, move, or remove annotations. |
| Arrow | <kbd>A</kbd> | Drag from the tail to the head. |
| Line | <kbd>L</kbd> | Drag. |
| Rectangle | <kbd>R</kbd> | Drag. The options contain a fill and round corners. |
| Ellipse | <kbd>O</kbd> | Drag. The options contain a fill. |
| Pen | <kbd>P</kbd> | Draw a free line. |
| Highlighter | <kbd>H</kbd> | Draw over a text. The text stays readable. |
| Text | <kbd>T</kbd> | Click, and write. To finish the text, press <kbd>⌘Return</kbd> or <kbd>Esc</kbd>. |
| Number | <kbd>N</kbd> | Click for each step. The number increases by one. |
| Stamp | <kbd>S</kbd> | Click to add a symbol, such as a check mark. |
| Spotlight | <kbd>F</kbd> | Drag over the important part. The rest becomes dark. |
| Redact | <kbd>X</kbd> | Drag over [private information](#hide-private-information). |
| Crop | <kbd>C</kbd> | Drag, and press <kbd>Return</kbd>. |
| Backdrop | <kbd>B</kbd> | Put the image on a color or a gradient. |

A white border and a drop shadow separate the annotations from the image:

- **Remove:** Click **White border** or **Shadow** in the bar at the top.
- **Exceptions:** A highlighter, a spotlight, and a redaction have no border and no shadow.

### Change an annotation

Every annotation stays editable:

| Goal | Action |
| --- | --- |
| Select an annotation | Click the annotation with the **Select** tool. |
| Select several annotations | Hold <kbd>⇧</kbd> and click the annotations, or drag around the annotations. |
| Move the selection | Drag the selection, or press the arrow keys. With <kbd>⇧</kbd>, an arrow key moves the selection by 10 pixels. |
| Change the size | Drag a handle. |
| Draw a square, a circle, or a line at a multiple of 45° | Hold <kbd>⇧</kbd> while you drag. |
| Bend an arrow | Drag the handle in the middle of the arrow. |
| Change a text | Double-click the text. |
| Change the color or the size of the line | Select another value in the bar at the top. |
| Reverse a change | Press <kbd>⌘Z</kbd>. The number of steps has no limit. |

After you draw an annotation, the annotation is selected. A line of the **Pen** or the **Highlighter** is the exception, so that the next line can start on the last one.

### Crop the image

1. Select the **Crop** tool.
2. Drag over the part that you want to keep.
3. Press <kbd>Return</kbd>.

- **Hidden part:** A crop hides the outer part of the image, but does not delete the part in the editor. Copied and saved images contain only the visible part.
- **Change:** To change the crop later, select the **Crop** tool again.
- **Remove:** To remove the crop, select the **Crop** tool, click **Whole image**, and press <kbd>Return</kbd>.
- **Missing confirmation:** If you copy or save the image before you press <kbd>Return</kbd>, Shots applies the crop first.

### Add a backdrop

A backdrop puts a colored area around the image, for example for a presentation or a website.

1. Select the **Backdrop** tool.
2. In the bar at the top, select a color or a gradient.
3. Select the space around the image: **S**, **M**, or **L**.
4. Turn **Round corners** and **Shadow** on or off.

To remove the backdrop, click **None**.

![The editor with a screenshot on a green gradient. The bar at the top shows eight colors and the sizes S, M, and L.](images/backdrop-light.png)

### Zoom the image

| Goal | Action |
| --- | --- |
| Zoom in or out | Pinch on the trackpad, hold <kbd>⌘</kbd> while you scroll, or press <kbd>⌘+</kbd> or <kbd>⌘−</kbd>. |
| Move an enlarged image | Scroll. |
| Show the whole image | Press <kbd>⌘9</kbd>. |
| Show the original size | Press <kbd>⌘0</kbd>. |

## Hide private information

Drag over the information with the **Redact** tool, and select a method:

| Method | Result | Use |
| --- | --- | --- |
| **Cover** | A solid area with the selected color | Every text |
| **Pixelate** | Large blocks of color | Faces and pictures |
| **Blur** | A soft area | Faces and pictures |

Copied and saved images do not contain the original pixels. To remove a redaction, select the redaction and press <kbd>⌫</kbd>.

> [!WARNING]
> Use only **Cover** for text, because the colors of a pixelated or blurred area depend on the text below.
> A program can compare the colors with the colors of known letters, and calculate the text.

### Find private text

1. Press <kbd>⇧⌘X</kbd>, or select the **Redact** tool and click **Find private text**.
2. Check the rest of the image.
3. Remove each wrong redaction with <kbd>⌫</kbd>.

Shots reads the image on your Mac, and covers the following types of text:

| Type | Condition |
| --- | --- |
| Email addresses | All addresses except `git@github.com`, `git@gitlab.com`, and `git@bitbucket.org` |
| Payment card numbers | 13 to 19 digits with a valid check digit |
| Bank account numbers | An IBAN with valid check digits |
| Telephone numbers | Numbers with `+` and the code of the country, and common formats without the code |
| IP addresses | IPv4 addresses, such as `192.0.2.1` |
| MAC addresses | Six groups with `:` or `-`, or three groups with `.` |
| Passwords | The value after a label, such as `password:` or `パスワード:` |
| Keys and tokens | The value after a label such as `token:`, keys of known services, JSON Web Tokens, and random texts with at least 24 characters |
| Credentials in a URL | The user name and the password before the `@` |
| Private words | The words from the [settings](#private-words) |

- **Cropped part:** The search also covers private text outside the crop, because you can remove the crop later.
- **Second search:** Another search adds covers only for text that has no cover.
- **Values on two lines:** Shots reads each line separately. Shots cannot find a value that continues on the next line, such as a long token or a bank account number.

> [!WARNING]
> The text recognition can miss a word. Check the rest of the image before you share the image.

## Copy, save, and share

| Goal | Action |
| --- | --- |
| Copy the image | Press <kbd>⇧⌘C</kbd>, or click **Copy**. |
| Save the image | Press <kbd>⌘S</kbd>, or click **Save**. The [settings](#change-the-settings) contain the folder and the format. |
| Save with another name or format | Press <kbd>⇧⌘S</kbd>. The extension of the name selects the format: `.png`, `.jpg`, `.heic`, or `.pdf`. |
| Send the image to another app | Drag **Drag image** in the lower right corner to the app. |
| Edit the annotations another day | Press <kbd>⌥⌘S</kbd>. Shots saves a `.shots` document. |
| Share the annotations without the hidden parts | Press <kbd>⌥⇧⌘S</kbd>. Shots saves [a copy without the hidden content](#share-an-editable-document). |
| Keep the image visible | Press <kbd>⌘P</kbd>. The image stays [above all windows](#pin-the-image). |
| Copy the text of the image | Press <kbd>⌥⌘C</kbd>. The result contains no text from a redaction or from outside the crop. |

- **Missing extension:** If the name has no known extension, Shots adds the extension of the format from the settings.
- **Second save:** After the first save, **Save** replaces the file that the first save created.

> [!WARNING]
> A `.shots` document contains the original image without redactions.
> Share a PNG, JPEG, HEIC, or PDF file, or [a copy without the hidden content](#share-an-editable-document).

### Close a window with changes

Shots asks you before a window with unsaved changes closes, also when you quit the app.

- **Running output:** If you quit Shots while the app copies or saves a capture, the app quits after the output ends. If the output fails, the app stays open and shows the reason.
- **Copied image:** After you copy the image, the window closes without a question.
- **Open document:** A window with a `.shots` document still asks you after a copy, because the file does not contain the changes.
- **Pinned or dragged image:** Shots still asks you after you pin or drag the image.
- **Crop:** A crop that you did not confirm is not a change. If you select **Save**, Shots applies the crop first.

### Pin the image

A pinned image has no window frame:

| Goal | Action |
| --- | --- |
| Move the image | Drag the image. |
| Change the size | Scroll. |
| Close the image | Double-click the image, press <kbd>Esc</kbd>, or click the cross in the upper right corner. |

### Share an editable document

A copy without the hidden content is a `.shots` document that other people can edit:

1. Press <kbd>⌥⇧⌘S</kbd>, or select **File** > **Save a Copy without the Hidden Content…**.
2. Enter a name, and save the copy.

| Part | In the copy |
| --- | --- |
| Redactions | A part of the image. Nobody can remove the redactions. |
| Image outside the crop | Missing |
| Annotations fully outside the crop and the background | Missing, also if the shadow of an annotation is visible |
| Spotlights | Editable, also outside the crop, because a spotlight makes the rest of the image dark |
| Other annotations | Editable |

The copy does not replace the open document, and the open document keeps the original image.

> [!WARNING]
> An annotation at the edge of the crop is complete in the copy, also the hidden part.
> For a text at the edge, a message mentions the hidden part.

## Change the settings

To open the settings, select **Settings…** in the menu of Shots, or press <kbd>⌘,</kbd> in a window.
The list on the left side shows the pages of the settings.

Bold values are the defaults:

| Page | Setting | Values | Effect |
| --- | --- | --- | --- |
| General | Start at login | On, **Off** | macOS starts Shots when you log in. |
| Capture | After a capture | **Open the editor**, Copy, Save | Shots opens, copies, or saves each screenshot after the capture. |
| Capture | Delay of a timed capture | 3 s, **5 s**, 10 s | The time before the selection starts |
| Capture | Sound | **On**, Off | A sound confirms each capture. |
| Shortcuts | One for each command | [The keys](#take-a-screenshot) | The keys start the command in every app. |
| Files | Save to | **Desktop** | The folder for saved images |
| Files | File format | **PNG**, JPEG, HEIC, PDF | The format of saved and dragged images |
| Files | Resolution | **All pixels**, 1x | With **1x**, an image from a Retina display has half the width and half the height. |
| Private text | Private words | **No words** | [**Find private text**](#find-private-text) also covers the words in the list. |

### Change a shortcut

1. Select the page **Shortcuts**, and click the shortcut.
2. Press the keys. The keys must contain <kbd>⌘</kbd>, <kbd>⌃</kbd>, or <kbd>⌥</kbd>, except for a function key.

- **Remove:** To remove the shortcut, press <kbd>⌫</kbd> instead of the keys.
- **Cancel:** To keep the shortcut, press <kbd>Esc</kbd> instead of the keys, or select another page.
- **Used keys:** If another command of Shots uses the keys, the other command loses its shortcut.

### Private words

The page **Private text** contains the list of your words.

- **Add:** Write the word in the field, and press <kbd>↩</kbd> or click **Add**.
- **Remove:** Click the cross next to the word.

The search compares the words with the text in the image:

- **Match:** Shots ignores the difference between `ACME`, `acme`, and `ＡＣＭＥ`.
- **Missing spaces:** The private word `Blue Heron` also covers `BlueHeron`.
- **Additional spaces:** The private word `BlueHeron` also covers `Blue Heron`, but not a part of `Blue Herons`. With an additional space, the match must consist of whole words.
- **Longer words:** The private word `Falcon` also covers a part of `Falconry`.
- **Several words:** An entry can contain spaces. In the image, all words of the entry must be on one line.
- **Storage:** The words stay in the settings on your Mac.

### Start at login

- **List of macOS:** While **Start at login** is on, the System Settings list Shots in the login items. If you remove Shots from the list, the switch turns off.
- **Blocked start:** If macOS blocks the start, the settings show a message. Turn on the switch, and allow Shots in the System Settings. To delete the entry from the login items, click **Remove**.

> [!IMPORTANT]
> macOS asks for another [approval](../README.md#approve-the-app) after each update.
> After an update, start Shots once and approve the app, so that Shots can start at the next login.

### Use the shortcuts of macOS

macOS uses <kbd>⇧⌘3</kbd>, <kbd>⇧⌘4</kbd>, and <kbd>⇧⌘5</kbd> for its own screenshots. To use the keys for Shots:

1. Open **System Settings** > **Keyboard** > **Keyboard Shortcuts** > **Screenshots**.
2. Turn off the shortcuts of macOS.
3. [Set the shortcuts](#change-a-shortcut) in the settings of Shots.

## Solve a problem

| Problem | Cause and solution |
| --- | --- |
| A window says that Shots needs access to the screen. | macOS has no permission for the build. An update can cause the problem. [Repair the permission](../README.md#allow-the-screen-recording). |
| A shortcut does nothing. | Another app uses the same shortcut. [Set another shortcut](#change-a-shortcut). |
| The icon is not in the menu bar. | The menu bar has too little space. Close another app, or open Shots again to see the settings. |
| A window is black in the screenshot. | The app protects its content. Shots cannot change the behavior of the app. |
| The image of a long page is incomplete. | A message contains the reason. Read [Continue after the end of a capture](#continue-after-the-end-of-a-capture) and [Check the image of a long page](#check-the-image-of-a-long-page). |
| A menu closes before the capture. | Use **Capture in 5 s**, and open the menu during the countdown. |

If the solution does not help, [open an issue](https://github.com/seijikohara/shots/issues).

## Keyboard shortcuts

- **Shortcuts for every app:** Read the [table of the commands](#take-a-screenshot).
- **Keys of the tools:** Read the [table of the tools](#annotate-the-screenshot).

The editor also has the following shortcuts:

| Keys | Action |
| --- | --- |
| <kbd>⌘Z</kbd> <kbd>⇧⌘Z</kbd> | Reverse or repeat a change. |
| <kbd>⌘C</kbd> | Copy the image. With the **Select** tool, copy the selected annotations. |
| <kbd>⇧⌘C</kbd> | Copy the image. |
| <kbd>⌥⌘C</kbd> | Copy the text of the image. |
| <kbd>⌘V</kbd> | Paste the copied annotations, also in another window. |
| <kbd>⌘D</kbd> | Duplicate the selection. |
| <kbd>⌘A</kbd> | Select all annotations. |
| <kbd>⌫</kbd> | Remove the selection. |
| <kbd>←</kbd> <kbd>→</kbd> <kbd>↑</kbd> <kbd>↓</kbd> | Move the selection by 1 pixel, or by 10 pixels with <kbd>⇧</kbd>. |
| <kbd>⇧⌘]</kbd> <kbd>⇧⌘[</kbd> | Move the selection to the front or to the back. |
| <kbd>⇧⌘X</kbd> | Find and redact private text. |
| <kbd>⌘S</kbd> | Save the image. |
| <kbd>⇧⌘S</kbd> | Save the image with another name. |
| <kbd>⌥⌘S</kbd> | Save an editable document. |
| <kbd>⌥⇧⌘S</kbd> | Save a copy without the hidden content. |
| <kbd>⌘P</kbd> | Pin the image above all windows. |
| <kbd>⌘+</kbd> <kbd>⌘−</kbd> | Zoom in or out. |
| <kbd>⌘9</kbd> <kbd>⌘0</kbd> | Show the whole image, or show the original size. |
| <kbd>⌘N</kbd> <kbd>⌘O</kbd> | Open the image on the clipboard, or open a file. |
| <kbd>⌘,</kbd> | Show the settings. |
| <kbd>⌘W</kbd> | Close the window. |
| <kbd>Esc</kbd> | End the current action. Without an action, remove the selection, and then return to the **Select** tool. |

### Use the controls with the keyboard

The controls of the editor and of the settings also work without the pointer:

| Keys | Action |
| --- | --- |
| <kbd>Tab</kbd> <kbd>⇧Tab</kbd> | Go to the next or the previous control. A group of options is one control. |
| <kbd>←</kbd> <kbd>→</kbd> <kbd>↑</kbd> <kbd>↓</kbd> | Go to another option in the same group. |
| <kbd>Space</kbd> <kbd>Return</kbd> | Use the control. |

- **Selection with an arrow key:** The colors, the backdrops, and the options in the settings change with the arrow key. For the other groups, press <kbd>Space</kbd> after the arrow key.
- **Focus on a control:** While a control has the focus, <kbd>Return</kbd> uses the control and does not confirm a crop.
- **Return to the image:** Click an annotation, and the arrow keys move the annotation again.
