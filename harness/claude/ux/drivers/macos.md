# Driver: desktop apps on macOS

For screens whose `interface` is `desktop` and whose `platform` is `macos`: windowed apps and menu bar apps. Every tool ships with macOS.

## Tools needed

- `open` and `osascript` (launch, quit, drive the app through System Events)
- `screencapture` (evidence)
- `pgrep` and `pkill` (is it running, stop it)
- `xcodebuild` or `swift` only when the brief says to build with them

Check each with `command -v <tool>`. When one is missing, run `bf evidence unreachable <check> --reason "<tool> missing for desktop screen <S-id>"`. Never pass.

## Permissions

macOS asks the human, not the agent, for two permissions of the program that runs the commands (the terminal or the agent's host app):

- **Accessibility** (System Settings, Privacy and Security, Accessibility): needed for every System Events call that clicks, types or reads a menu, a window or an accessibility value.
- **Screen Recording** (System Settings, Privacy and Security, Screen Recording): needed for `screencapture` to show the app's windows and menus; without it the picture holds only the desktop.

Check both before the first step:

- Accessibility: `osascript -e 'tell application "System Events" to get name of first process'`. An error that says the program is not allowed assistive access (error -1719 or -25211) means it is missing.
- Screen Recording: take one `screencapture -x <scratch>/probe.png` with the app's window open, and look at it. A picture with no app window means it is missing.

A missing permission is never worked around and never asked for while the human is absent. Each step that needs it is `bf evidence unreachable <check> --reason "<permission> permission missing for desktop screen <S-id>: grant it to <program> in System Settings"`. A step that needs neither (launch, quit, a file the app writes) still runs.

## Start the product

Build it as the brief says. Launch the built app by its path, never by name from `/Applications`: `open -n -F <path>/<App>.app --args <args>`. Use a throwaway home for its files when the app allows it (`--env HOME=<scratch>/home`).

Wait for it with a fixed number of tries: `for i in 1 2 3 4 5 6 7 8 9 10; do pgrep -x "<process>" && break; sleep 1; done`. If it is not running after the last try, every step is unreachable with the reason "the app did not start".

## Act

Drive the app through System Events. `<process>` is the app's process name (`pgrep -lx` shows it).

- Click the status item of a menu bar app: `osascript -e 'tell application "System Events" to tell process "<process>" to click menu bar item 1 of menu bar 2'`
- Click a menu item it opens: `osascript -e 'tell application "System Events" to tell process "<process>" to click menu item "<title>" of menu 1 of menu bar item 1 of menu bar 2'`
- Click a menu of the app's own menu bar: `... click menu item "<title>" of menu "<menu>" of menu bar item "<menu>" of menu bar 1`
- Read the titles of a menu: `... get name of every menu item of menu 1 of menu bar item 1 of menu bar 2`
- Read the windows' titles: `... get name of every window`
- Press a key or type: `... keystroke "<text>"`, `... key code 53` (escape)
- Read an accessibility value: `... get value of <element> of window 1`, `... get description of <element>`, `... get role description of <element>`, and `... get entire contents of window 1` to list every element once.

Run one command per journey step. Close an open menu with escape before the next step.

## Capture evidence

- A picture of the screen: `screencapture -x <scratch>/<id>.png`. A picture of one window or menu: read its `position` and `size` with `osascript` and pass them as `screencapture -x -R x,y,w,h <scratch>/<id>.png`.
- The text the app shows: save the output of the `osascript` read into `<scratch>/<id>.txt`.
- For each accessibility item, read the element's role, name (`description` or `title`) and value; an element with no name fails 4.1.2. Run once with Increase Contrast on only if the brief allows changing the setting; otherwise that item is unreachable.
- Attach one file per step with the step evidence command and name the method in the sentence, for example `(via osascript)`.

## Stop

Quit the app: `osascript -e 'tell application "<App>" to quit'`, then, if it is still running after a fixed number of tries, `pkill -x "<process>"`. Remove nothing outside the scratch folder.
