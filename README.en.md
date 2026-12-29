# SKVOZA VOICE

**English** · [Русский](README.md)

**MrPanica fork for Windows x64.** Open [GitHub Actions](https://github.com/MrPanica/SKVOZA-VOICE/actions/workflows/windows.yml), choose a successful run on `main` and download the `SKVOZA-VOICE-Windows-x64` artifact. Extract the archive and run `skvoza-voice.exe`. The archive includes a SHA-256 checksum and a link to the exact source revision.

Disabling live typing skips interim recognition and processes complete phrases. Wording and punctuation can differ between modes.

**Ctrl + Left Alt on Windows.** Click **По нажатию** in Settings, hold Ctrl and left Alt in either order, then release both keys. The field will show `Ctrl + Left Alt`. Ctrl + Shift and Shift + Left Alt also work. In toggle mode, dictation switches once on release. Adding another key, as in Ctrl + Alt + K, cancels the gesture. Right Alt (AltGr) is excluded from these pairs. System shortcuts, including keyboard layout switching, remain active.

Press **Ctrl + Shift + Space**, speak, then press the shortcut again. SKVOZA VOICE types into the active text field on Windows, Linux and macOS. The bundled [TinyASR](https://github.com/dkaraush/tinyasr) model recognizes Russian, English and Ukrainian on your CPU. Dictation works offline.

![Dictation indicator with a microphone, live audio level and timer](docs/dictation.gif)

## Original upstream release 0.5.3 without fork changes

| Platform | Download |
| --- | --- |
| Windows 10 / 11 · x64 | [EXE](https://github.com/coremraz/SKVOZA-VOICE/releases/download/v0.5.3/SKVOZA-VOICE-Windows-x86_64.exe) · [ZIP](https://github.com/coremraz/SKVOZA-VOICE/releases/download/v0.5.3/SKVOZA-VOICE-Windows-x86_64.zip) |
| Linux · x86-64 | [TAR.GZ](https://github.com/coremraz/SKVOZA-VOICE/releases/download/v0.5.3/SKVOZA-VOICE-Linux-x86_64.tar.gz) |
| macOS 14.2+ · Apple Silicon / Intel · experimental | [ZIP](https://github.com/coremraz/SKVOZA-VOICE/releases/download/v0.5.3/SKVOZA-VOICE-macOS-universal.zip) |

[Release notes](https://github.com/coremraz/SKVOZA-VOICE/releases/tag/v0.5.3) · [Source code](https://github.com/coremraz/SKVOZA-VOICE/releases/download/v0.5.3/SKVOZA-VOICE-source.zip) · [SHA-256](https://github.com/coremraz/SKVOZA-VOICE/releases/download/v0.5.3/SHA256SUMS.txt)

On Windows, the EXE runs on its own. On Wayland, paste the finished transcript with **Ctrl + V**. The Mac build has an ad hoc signature and has yet to be tested on a physical Mac.

## First dictation

1. Open SKVOZA VOICE. Settings appear on first launch. The interface is in Russian. Select your microphone and speech language under **Язык речи**. The default is Russian.
2. Close settings with **Esc** or the close button. The app stays in the system tray or menu bar.
3. Place the caret where you want the text. Press and release **Ctrl + Shift + Space** (Control on Mac). Wait for the microphone and timer, then speak. Keep the same field focused.
4. Press the shortcut again or click the stop button. The app finishes the last words and leaves the text in the field. It does not press Enter.

Drag the dots or level meter to move the indicator. The app remembers the position. Click **К курсору** in settings to put it back by the cursor. To cancel, press Esc or right-click the indicator. Text already entered can remain if the editor cannot verify it. On Wayland, use `skvoza-voice --cancel`.

## Settings

Click the tray icon or the menu bar icon to reopen settings. Changes apply immediately. Right-click for quick actions and **Выйти** (Quit).

![SKVOZA VOICE settings on Windows](docs/panel.png)

| Control | What it does |
| --- | --- |
| Микрофон | Follow the system input or pick a specific device. If a selected device is disconnected, reconnect it or switch back to the system input. |
| Язык речи | Choose Russian, English or Ukrainian. |
| По нажатию (Windows) / Горячие клавиши | Click the shortcut and press a new combination. Esc cancels and Backspace restores the default. If registration fails, the old shortcut stays active. On Wayland, use the desktop shortcut dialog. |
| Вводить по ходу речи | Enter text as you speak or wait until recording stops. |
| Предлагать копирование | Show a copy prompt when automatic typing fails. Off by default, including after an update. Available on systems with a floating indicator. Click **Скопировать диктовку** to copy or × to dismiss. The prompt closes after copying or after 15 seconds. |
| Запускать при входе в систему | Start at login for your user account. Off by default. Turn it off before moving the app and back on from the new location. |
| Цвет акцента | Select a preset or type a six-digit hex color for the controls and recording indicator. |

## Recording and history

- **При удержании** sets an independent hold-to-talk shortcut on Windows. It starts unassigned. Click the field, then press and release left Alt, either Ctrl or Shift, a function key, or a combination. Click the field and press Backspace to clear it. Esc cancels the edit.
- Hold the shortcut and speak when the indicator appears. Single modifiers and modifier pairs wait 180 ms so left Alt can coexist with Ctrl + left Alt for toggling. Release any key in the shortcut to insert the final text. Esc cancels recording. Live typing applies only to regular dictation.
- **Приглушать другие звуки** on Windows lowers active playback sessions to 20% of their previous volume. Stopping or cancelling restores the previous levels unless you changed them manually.
- **История диктовок** in Settings or the tray opens local history. Enable saving and set the limit from 1 to 1000 (default 30). Click a transcript to expand it. Hover over the copy and trash icons to see their labels. Turning saving off keeps existing entries available. Select **Очистить историю** to remove them all.

![Dictation history](docs/history.png)

## Windows 10 and 11 · x64

Run the downloaded EXE or extract the ZIP and open **SKVOZA VOICE.exe**. No installation or administrator privileges are required. Allow desktop apps to use your microphone. Normal dictation leaves the clipboard intact.

In compatible UI Automation fields, including Chromium editors, SKVOZA VOICE verifies the text before the caret and corrects the ending without selecting a word. A change of focus, a manual selection or a mismatch stops automatic replacement.

To update, quit from the tray, replace the EXE and launch it again. Keep the same filename and location if you use launch at login.

## Linux · x86-64

Extract the archive, enter the `SKVOZA-VOICE` directory and run `./skvoza-voice`. For settings without a tray icon, run `./skvoza-voice --settings`. The tray uses StatusNotifierItem and session D-Bus. For audio, install the PulseAudio tools (`pactl` and `parec`), PipeWire tools (`pw-dump` and `pw-record`), or ALSA's `arecord`.

**X11.** The app uses XTEST to paste confirmed phrases with Ctrl + V. This replaces the contents of the system clipboard. Use the tray's copy action for editors with a different paste shortcut.

**Wayland.** Install `wl-clipboard`. Click **Назначить…** to assign a shortcut through the GlobalShortcuts portal. If unavailable, bind a desktop shortcut to the full executable path followed by `--toggle`. Press once to record and again to copy the transcript. Paste it with **Ctrl + V**. Without XWayland, recording status uses `notify-send` notifications.

## macOS 14.2+ · Apple Silicon and Intel

Extract the ZIP and move **SKVOZA VOICE.app** to Applications. Grant microphone access. For automatic typing, enable SKVOZA VOICE in **System Settings → Privacy & Security → Accessibility**. If access is unavailable, copy the transcript from the menu and press ⌘V. The universal build is ad hoc signed, without Developer ID or Apple notarization. macOS may block it. You can also build from source on your Mac.

## Privacy and text entry

The microphone opens when you start recording. A session lasts up to about five minutes. The app keeps the latest transcript in memory for up to five minutes for the copy action. Audio is never archived. Optional text history is disabled by default. When enabled, completed transcripts are stored in `history.dat` next to the settings file, protected by user-scoped DPAPI on Windows or file permissions 0600 on Linux and macOS. Your editor and clipboard manager may keep their own history.

In compatible Windows and macOS fields, the app reads the active text to check the caret and safely revise recent words. Other editors may receive only confirmed phrases. If verification fails, copy the last dictation from the tray and review any text already typed before pasting. A selection can be replaced by the first insertion. Avoid dictating into password fields.

On Windows, the app gives the editor up to 1.2 seconds to reflect its last edit. Recognition continues during that interval. If automatic typing stops, **Без ввода** appears under the meter. If the audio stream fails, the app keeps the text already entered. You can copy the latest transcript from the tray for up to five minutes even if the prompt is off or has already closed.

## Build and test

Install stable Rust. On Windows, install the MSVC build tools and Windows SDK. The repository includes both models. Cargo needs network access to fetch dependencies on the first build.

```sh
cargo build --release --locked
cargo test --release --locked
cargo run --release --example check -- sample.wav en
```

The example accepts a 16-bit PCM WAV file. For a static Linux executable, install the `x86_64-unknown-linux-musl` target and add `--target x86_64-unknown-linux-musl` to the build command.

For the universal Mac app, install Xcode Command Line Tools and run the following from the project directory.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
sh packaging/macos.sh
```

The result is `target/SKVOZA VOICE.app`. See the [test report in Russian](docs/TESTS.md) for tested environments and limitations.

## License

SKVOZA VOICE is released under [GPL-3.0-or-later](LICENSE). It includes [TinyASR at revision 39021c5](https://github.com/dkaraush/tinyasr/tree/39021c5372df3d311c9968583c60331e03ab097b), `en-ru-uk.tzf.gz` and `silero_vad.onnx.gz`. See the [upstream model and training data notes](https://github.com/dkaraush/tinyasr/blob/39021c5372df3d311c9968583c60331e03ab097b/README.md) and [third-party notices](THIRD-PARTY.txt).
