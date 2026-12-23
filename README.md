# Dark Unity Screen Recorder

English | [Русский](README.ru.md)

Screenshots and screen recording for Windows. Software "from the people, for the people".

## Features
- Area screenshots with drawing, text, blur, solid fill and numbered markers
- Recording of an area, window or screen with system audio and microphone
- Instant replay of the last 30–120 seconds
- FPS counter

## Requirements
- Windows 10 or 11, 64-bit
- [FFmpeg](https://ffmpeg.org/) 6.0 or newer: `ffmpeg.exe` next to the app or in `PATH`

## Hotkeys
| Keys | Action |
|---|---|
| Ctrl+Alt+Shift+B | Turn instant replay on or off |
| Ctrl+Alt+Shift+S | Save the replay |
| Ctrl+Alt+Shift+F | FPS counter (requires administrator rights) |

Screenshot and recording hotkeys can be changed in the settings.

## Building
You need [Rust](https://rustup.rs/):

    cargo build --release

Installer (requires Inno Setup 6.3+): run `build-installer.bat`.

## License
[MIT-0](LICENSE). Do whatever you want: use, modify, distribute or sell it. No attribution required.
It would be great if you published the source of your changes, but that's on your conscience. This belongs to the people.

Improving it with AI is welcome. I'll be glad if it really helps you.

Yours,
the DarkUnityTeam project
