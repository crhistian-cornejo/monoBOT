# monoBOT 0.0.16

## New

- **Android simulator beside iOS.** Projects with an Android target get a second simulator column, so iOS and Android can stay open together. Booting from the column starts the SDK emulator with its native shared screen (`-share-vid`, window hidden). An emulator that was already running without that flag still shows its screen through screenshots. Taps map onto the device.
- **Integrated browser.** The right panel, and the classic sidebar, have a Browser: type an address, keep `http`/`https`, or search when the text is not a host.
- **Integrated video.** Paste a YouTube, Vimeo or file link, or open a local video (`mp4`, `m4v`, `mov`, `webm`). On macOS local files play with the system player.

## Improved

- **Focused and Classic are a coding IDE.** Captains, captain group chats, and the Agents, Swarm and In flight chrome are gone from those surfaces. Coding chats stay. Simulator columns show up only for projects that have those targets: on the left in Classic, on the right of the editor in the box layout.

## Updates

monoBOT checks for updates when it opens and every four hours. A new version
downloads by itself; restart to install it. On Windows it also installs when
you quit. If an update can't finish, the sidebar offers the installer to
download by hand.

## Before you install

- This release is for macOS and Windows. Linux builds are paused.
- macOS is the main verified platform for the app itself. Windows still needs
  wider runtime testing; see [known limitations](../in-progress/limitations.md).
