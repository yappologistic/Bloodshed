<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/lockup-dark.png">
    <img alt="Bloodshed" src="assets/logo/lockup-light.png" width="560">
  </picture>
</p>

<p align="center">
  Open apps and files, move windows, find what you copied, work things out.<br>
  One key, a few letters, and it is done. For Linux, Windows and macOS.
</p>

<p align="center">
  <a href="https://github.com/yappologistic/Bloodshed/releases/latest"><b>Download</b></a> ·
  <a href="#what-it-does">What it does</a> ·
  <a href="#skins">Skins</a> ·
  <a href="#speed">Speed</a> ·
  <a href="#building-it">Building it</a>
</p>

<p align="center">
  <img alt="The launcher with suggestions and commands, in a frame of thorns and worked metal around a heart" src="assets/readme/bloodshed.webp" width="820">
</p>
<p align="center">
  <img alt="A sum with its answer" src="assets/readme/answer.webp" width="32%">
  <img alt="The clipboard history" src="assets/readme/clipboard.webp" width="32%">
  <img alt="Holding Enter to stop a process while the row fills with blood" src="assets/readme/hold.webp" width="32%">
</p>

Bloodshed is a launcher and a set of desktop tools in one native program. There is no account and no server. It sends nothing anywhere: your clipboard, notes and searches stay on your computer.

## Getting it

| System | File |
|---|---|
| Ubuntu 22.04 or later, Debian 12 or later | `.deb` |
| Fedora | `.rpm` |
| Arch | `.pkg.tar.zst`, or the `PKGBUILD` |
| Any other Linux | `.AppImage` or `.tar.gz` |
| Windows 10 and 11 | `setup.exe`, or the `.zip` to run it without installing |
| macOS 15 or later, Apple silicon | `.dmg` |

All of them are on the [releases page](https://github.com/yappologistic/Bloodshed/releases/latest), with [install steps for each system](packaging/notes/1.0.1.md). The Windows and macOS files are not signed with a paid certificate, so both systems warn you the first time. The install steps show what to press.

Then press **Ctrl+Space**, or **Option+Space** on a Mac, and type. You can change the key in Settings.

## What it does

**Find and open**
- Apps, files and folders, open windows, and every command below, in one search
- Quicklinks for pages and searches you use often
- Your own scripts, run by name
- Aliases and hotkeys for anything in the list

**Answers as you type**
- Sums: `129.50 * 1.2`, `hypot(3, 4)`, `100 * 8%`
- Units, dates and time zones

**What you copied and what you type often**
- Clipboard history with text, pictures, links and colours, with a list of apps it must never record
- Snippets, notes, emoji and symbols

**Windows**
- Halves, thirds, corners and your own zones, by keyboard
- Keep a window on top, or jump to any open one

**Tools**
- Pick a colour from the screen, measure in pixels, capture a region
- Rename or resize many files at once, with a preview
- Format JSON, encode, decode, hash, convert case, test a regular expression
- QR codes, passwords, timers and a stopwatch
- Edit the hosts file, stop a process, keep the computer awake, find the pointer

Restarting, shutting down, logging out, stopping a program, emptying the trash, clearing the clipboard history and deleting a snippet or a quicklink all ask you to hold the key down until the row fills with blood. A slip of the finger does nothing. A deleted note and a bulk rename can be undone. With a screen reader on, a second press confirms instead.

## Skins

<table>
  <tr>
    <td align="center"><img alt="The Garnet skin" src="assets/readme/garnet.webp"><br>Garnet</td>
    <td align="center"><img alt="The Reliquary skin" src="assets/readme/reliquary.webp"><br>Reliquary</td>
    <td align="center"><img alt="The Nightshade skin" src="assets/readme/nightshade.webp"><br>Nightshade</td>
  </tr>
  <tr>
    <td align="center"><img alt="The Ossuary skin" src="assets/readme/ossuary.webp"><br>Ossuary</td>
    <td align="center"><img alt="The Plague skin" src="assets/readme/plague.webp"><br>Plague</td>
    <td align="center"><img alt="The Ashen skin" src="assets/readme/ashen.webp"><br>Ashen</td>
  </tr>
</table>

Type *change skin* to try them. Every skin is made of the same worked metal, stone and glass, lit in real time. All of them are tested so that text stays easy to read.

**Low power mode** is for weak computers. It drops the lighting and keeps the colours, and turns itself on when there is no graphics card to use.

## Speed

Measured with the Linux package on Ubuntu 24.04 with X11, on four shared processor cores and without a graphics card. Medians of at least three rounds of five shows and 35 letters each.

| | Low power | Full effects |
|---|---|---|
| From the order to the window on screen | 16 ms | 16 ms |
| From a letter to the next picture | 7 ms | 10 ms |
| Memory while hidden, highest round | 13 MB | 51 MB |
| Memory while shown | 48 MB | 150 MB |
| Processor while hidden | 0 % | 0 % |

The full effects were drawn by the processor here, so a graphics card will give other numbers in that column. At 200 % scale the window takes 23 to 27 ms and a letter 7 to 16 ms. The search itself needs 0.12 ms for one more letter over 100,000 files, and 0.78 ms in the slowest hundredth.

## Good to know

**Linux with X11** has everything. **Wayland** desktops keep some things from every app:

- **The key.** On GNOME, Settings has a button that enters it into GNOME's own shortcuts. KDE may ask you, or refuse. Where nothing else works, bind a key to `bloodshed ctl toggle` in your desktop's settings. The key works while Bloodshed is running.
- **Other apps' windows.** Moving them works on KDE Plasma, sway and Hyprland. On GNOME it needs the Window Calls extension.
- **Pasting.** GNOME asks once for permission.
- **Picking a colour, measuring and capturing.** GNOME asks once here too, and its top bar stays above the frozen picture, which sits a little low. What you pick is still exactly what you see.
- **Apps never to record.** GNOME does not say which app a copy came from. While that list has an entry, nothing at all is recorded there.
- **The first letters.** What you type in the moment before the window opens goes to the app you were in. On X11 nothing is lost.
- **Sharpness.** On GNOME with fractional scaling the text is slightly soft, because the window has to go through X11 to see what you copy. Start it with `BLOODSHED_BACKEND=wayland` if you prefer it sharp; the history then misses copies made while the window is hidden.

With a graphics driver but no compositor on X11, the window can be black for a moment when it comes back, until its first picture is drawn. Ending the session within half a second of typing into a note loses those last letters.

**On a Mac**, moving windows and pasting need the Accessibility permission. Picking a colour, measuring and capturing need Screen Recording.

## Building it

Bloodshed is two parts. The engine, in [`engine`](engine), is written in [Blood](https://github.com/anomalyco/blood) and makes every decision: what matches, what comes first, what an action does. The window, in [`crates`](crates), is drawn with [Rune](https://github.com/anomalyco/rune) and carries those decisions out.

```bash
bash packaging/toolchain.sh
```

```bash
cargo run --release -p bloodshed
```

The first command installs the exact Rust and Blood versions this uses. On Windows, run `packaging/toolchain.ps1` instead. On Linux, install `gcc`, `clang` and `lld` before it.

To check a change:

```bash
bash packaging/test.sh
```

On Debian and Ubuntu, `packaging/linux/desktop.sh` installs the virtual desktop those tests run on.

## Licence

[GPL-3.0](LICENSE). Fonts, emoji names and other work by other people are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
