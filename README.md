<div align="center">

<img src="parrot-tempo.webp" alt="Parrot Tempo logo" width="120" />

# Parrot Tempo

**Free, private, offline text-to-speech for listening faster on Windows.**

A fork of [Parrot](https://github.com/rishiskhare/parrot).

[![CI](https://github.com/karolwieczorek/parrot-tempo/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/karolwieczorek/parrot-tempo/actions/workflows/ci.yml?query=branch%3Amain)
[![Latest release](https://img.shields.io/github/v/release/karolwieczorek/parrot-tempo)](https://github.com/karolwieczorek/parrot-tempo/releases/latest)
![Platform](https://img.shields.io/badge/platform-Windows-lightgrey)
![License](https://img.shields.io/badge/license-MIT-blue)

https://github.com/user-attachments/assets/50e6eefc-9d9e-4d30-981e-a371d2809f33

[Releases](https://github.com/karolwieczorek/parrot-tempo/releases) · [Build from source](#build-from-source)

</div>

## What's different from Parrot

Parrot Tempo is in early development. So far it adds:

- **A tray icon that follows your selection** (Windows). Select text in any app and the tray icon turns into a play button: left-click it to read the text. While reading it's a pause button, so a click pauses or resumes. Right-click opens the menu.
- **A player in the speaking pill.** Hover the pill to open it: seek bar, previous and next sentence, play/pause, and speed from 0.75x to 2x (click or scroll the speed chip).
- **A new tray menu** with Read selection, Read clipboard, Read last text again, Pause, Stop, and Speed and Voice submenus.
- **New settings** with General, Shortcuts, Languages, Models, History and About pages. Each shortcut has its own keys, reset and on/off switch, and the row tells you when another app already uses its keys.
- **A second voice model, Supertonic 3** (optional). It adds 24 languages, including German, Polish, Russian and Korean. Download it in **Settings → Models**.
- **Several languages at once.** Save languages with a voice model and a voice for each, and each text is read in the language it's written in (see [Languages and voices](#languages-and-voices)).
- **Its own app identity, without auto-updates.** Check the [releases page](https://github.com/karolwieczorek/parrot-tempo/releases) for new versions.

Planned:

- Change speed instantly from 0.5x to 3x, without waiting for speech to be generated again
- A voice picker in the player
- Optional GPU acceleration (DirectML), with CPU fallback

## How it works

1. Select text in any app.
2. Press `Option+Space` on macOS or `Ctrl+Space` on Windows and Linux.
3. Parrot Tempo reads it aloud. Press the shortcut again to stop.

You can change the shortcut or switch it off in **Settings → Shortcuts**. The same page has shortcuts for play/pause (`Option+P` on macOS, `Alt+P` on Windows, off until you switch it on), Stop, Read clipboard and Read last text again.

Speech is generated on your computer by [Kokoro-82M](https://huggingface.co/hexgrad/Kokoro-82M), a ~200 MB model that runs on any modern CPU. For more languages you can add [Supertonic 3](https://huggingface.co/supertone-oss-archive/supertonic-3), a ~380 MB model that also runs on the CPU. Your text never leaves your device.

## Install

Parrot Tempo is in early development. There are no published installers yet. Check the [Parrot Tempo releases page](https://github.com/karolwieczorek/parrot-tempo/releases) for future builds, or run the app from source using the instructions below.

### Build from source

Install [Rust](https://rustup.rs/), [Bun](https://bun.sh/) and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your platform. On Linux, see the [additional dependencies](CONTRIBUTING.md#prerequisites).

```sh
git clone https://github.com/karolwieczorek/parrot-tempo.git
cd parrot-tempo
bun install
bun run tauri dev
```

On first launch, the app downloads the speech model once. After that, it works offline.

## Platform notes

### Windows

Parrot Tempo is developed and tested on Windows 11. To build from source you need the [Windows Tauri prerequisites](https://tauri.app/start/prerequisites/#windows): Visual Studio Build Tools with the "Desktop development with C++" workload, and WebView2, which Windows 11 already includes.

Versions up to 0.1.4 kept their data in Parrot's folder, `%APPDATA%\com.rishiskhare.parrot`. The first start of 0.2.0 or later moves your settings, history and voice model from there to `%APPDATA%\com.hypnagogia.parrottempo`, so nothing is downloaded again.

### macOS and Linux

The app still builds for macOS and Linux, as inherited from Parrot, but these platforms are not tested in this fork, and the planned features above are Windows-only for now.

macOS requires macOS 13.4 or later on Apple Silicon. The app asks for Accessibility permission, which it needs to copy the text you select.

Linux requires glibc 2.38 or later (for example, Ubuntu 24.04 or Fedora 39 and later).

On Wayland, bind a key in your desktop environment to run the command below. It starts or stops speaking.

```sh
pkill -USR2 -n parrot-tempo
```

<details>
<summary>GNOME, KDE, Sway, and Hyprland examples</summary>

- **GNOME:** Settings → Keyboard → Keyboard Shortcuts → Custom Shortcuts, add a shortcut with the command `pkill -USR2 -n parrot-tempo`
- **KDE Plasma:** System Settings → Shortcuts → Custom Shortcuts, create a **Command/URL** shortcut with `pkill -USR2 -n parrot-tempo`
- **Sway / i3:** `bindsym $mod+o exec pkill -USR2 -n parrot-tempo`
- **Hyprland:** `bind = $mainMod, O, exec, pkill -USR2 -n parrot-tempo`

</details>

<details>
<summary>Troubleshooting</summary>

- The speaking overlay is off by default on Linux (Settings → General → Show Overlay) because some compositors treat it as the active window and steal focus.
- If you see `error while loading shared libraries: libgtk-layer-shell.so.0`, install `libgtk-layer-shell0` (Ubuntu/Debian) or `gtk-layer-shell` (Fedora, Arch).

</details>

## Languages and voices

Parrot Tempo reads 33 languages with two voice models:

- **Kokoro-82M**, downloaded on first launch, has 54 voices for English (US and UK), Spanish, French, Hindi, Italian, Japanese, Brazilian Portuguese and Mandarin Chinese.
- **Supertonic 3**, optional, has 10 voices that each speak all of its languages: Arabic, Bulgarian, Croatian, Czech, Danish, Dutch, English, Estonian, Finnish, French, German, Greek, Hindi, Hungarian, Indonesian, Italian, Japanese, Korean, Latvian, Lithuanian, Polish, Portuguese, Romanian, Russian, Slovak, Slovenian, Spanish, Swedish, Turkish, Ukrainian and Vietnamese. To add it, open **Settings → Models**, read its license and click **Accept & Download**.

Parrot Tempo starts out with your system language. In **Settings → Languages** you can save more languages, choose a voice for each, and put them in order. When both models read a language, you also choose which one reads it. With auto-detect on, each text is read in the saved language it is written in (the first one when that can't be told); the tray menu's **Language** submenu switches to one language for everything.

<details>
<summary>All Kokoro voices</summary>

| Language               | Female voices                                                              | Male voices                                                |
| ---------------------- | -------------------------------------------------------------------------- | ---------------------------------------------------------- |
| English (US)           | Alloy, Aoede, Bella, Heart, Jessica, Kore, Nicole, Nova, River, Sarah, Sky | Adam, Echo, Eric, Fenrir, Liam, Michael, Onyx, Puck, Santa |
| English (UK)           | Alice, Emma, Isabella, Lily                                                | Daniel, Fable, George, Lewis                               |
| Spanish                | Dora                                                                       | Alex, Santa                                                |
| French                 | Siwis                                                                      | -                                                          |
| Hindi                  | Alpha, Beta                                                                | Omega, Psi                                                 |
| Italian                | Sara                                                                       | Nicola                                                     |
| Japanese               | Alpha, Gongitsune, Nezumi, Tebukuro                                        | Kumo                                                       |
| Portuguese (Brazilian) | Dora                                                                       | Alex, Santa                                                |
| Chinese (Mandarin)     | Xiaobei, Xiaoni, Xiaoxiao, Xiaoyi                                          | Yunjian, Yunxi, Yunxia, Yunyang                            |

</details>

## Contributing

Contributions are welcome via [pull requests](https://github.com/karolwieczorek/parrot-tempo/pulls). See [Build from source](#build-from-source) to get started.

## Credits and license

Parrot Tempo is a fork of [Parrot](https://github.com/rishiskhare/parrot) by [Rishi Khare](https://github.com/rishiskhare) (© 2026 Rishi Khare). Parrot is itself a fork of [Handy](https://github.com/cjpais/Handy) by [CJ Pais](https://github.com/cjpais) (© 2025 CJ Pais).

Speech synthesis uses [Kokoro-82M](https://huggingface.co/hexgrad/Kokoro-82M) and, if you download it, [Supertonic 3](https://huggingface.co/supertone-oss-archive/supertonic-3) by Supertone. Parrot Tempo, Parrot and Handy are distributed under the [MIT License](LICENSE). The Supertonic 3 model is not: it is under the [BigScience OpenRAIL-M license](src-tauri/licenses/supertonic-3/LICENSE), which limits what it may be used for.
