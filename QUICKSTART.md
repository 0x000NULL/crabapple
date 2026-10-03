# Crabapple: quick start

Crabapple is a cycle-accurate NES / Famicom emulator. It has its own library, a pause menu,
save-state slots, rewind, settings and a developer bench. No BIOS is involved, and Famicom Disk
System images aren't supported.

## Run it

- **Windows**: unzip, then double-click `crabapple.exe` or run it from a terminal.
- **macOS** (no package yet; build from source with `cargo build --release -p nes-frontend`):
  run `./crabapple`.
  - The binary isn't notarised, so the first launch may need *System Settings › Privacy &
    Security › Open Anyway*.
  - There's no app bundle, so the Dock shows a generic icon.
- **Linux**: run `tar xzf crabapple-*.tar.gz`, then `./crabapple`. It needs ALSA (`libasound2`)
  and an X11 or XWayland display.

With no arguments the **library** opens. Add your game folder in *Settings › System* (type or
paste the path and press Enter), or give it on the command line:

```
crabapple --library "D:\Games\NES"
crabapple "D:\Games\NES\Some Game (USA).zip"   # play straight away (.nes, or a .zip holding one)
crabapple --scale 3 "Some Game.nes"            # a fixed 3x picture in a window that size
crabapple --slot 2 "Some Game.nes"             # start from save-state slot 2 (1-8)
crabapple --fullscreen --exit-on-quit "Some Game.nes"   # for launchers and the couch
```

`--fullscreen` is a borderless window covering the display, for that run only (nothing is
saved; off Windows it uses the remembered window size). `--exit-on-quit` makes the pause menu's
QUIT close the program instead of opening the library.

## Keys (defaults, rebindable in Settings)

| NES | Player 1 | Player 2 | Gamepad |
|---|---|---|---|
| A / B | Z / X | G / F | South / East |
| Start / Select | Enter / Right Shift | 2 / 1 | Start / Select |
| D-pad | Arrow keys | W A S D | D-pad or left stick |

Menus use player 1's bindings: A confirms, B goes back, and Select/Start turn pages. In
Settings, each NES button has a keyboard keycap and a gamepad keycap. Click one, then press the
new key or pad button. The first gamepad plays as player 1 and the second as player 2.

| Key | Action |
|---|---|
| Esc or P | pause menu (resume, save/load slot, reset, settings, bench, quit) |
| Guide, or Select+Start held 1 s (gamepad) | pause menu, so a controller alone can reach QUIT |
| Tab (hold) | fast-forward (the speed limit is in Settings) |
| Backspace (hold) | rewind (how many seconds is set in *Settings › Saves*; 0 turns it off) |
| F1 / F3 | save / load the current state slot |
| F2 | save states screen |
| F4 | the console's reset button |
| F5 | write the game's `.sav` now (it's also written every second while it changes, and on quit) |
| N | advance one frame while paused |
| F11 | screenshot (a PNG beside the ROM) |
| F12 | bench (developer view) |

## Accessories

The accessories are under *Settings › Saves · Accessories*.
- **Zapper (controller port 2):** aim with the mouse and click to fire. A right-click fires away
  from the screen, the same as pointing the gun away. Try Duck Hunt or Hogan's Alley.
- **Four Score:** players 3 and 4 use the third and fourth gamepads. They have no keyboard
  bindings.

## Picture

*Settings › Screen & sound* has:
- the picture size (whole-number scales);
- the overscan crop (8 lines at the top and bottom);
- the 8:7 pixel shape of an NTSC set;
- the filters: scanlines, frame blend, or **NTSC TV**, which decodes a simulated composite
  signal (colour bleed, fringes and dot crawl, as a TV showed them).

PAL and Dendy games run at their own speed with the PAL colour table.

## Where things are kept

- **Game saves:** `<rom>.sav` beside the ROM.
- **Save states:** eight slots per game, `<rom stem>.s1.state` … `.s8.state`, beside the ROM.
- **Settings:** `settings.toml`, in plain TOML that's safe to edit:
  - Windows: `%APPDATA%\crabapple\settings.toml`
  - macOS: `~/Library/Application Support/crabapple/settings.toml`
  - Linux: `~/.config/crabapple/settings.toml`
- **Library index and title pictures:** the `crabapple/` folder in the user cache folder.

## Recording a play-through

`crabapple --record-input run.toml <rom>` writes the buttons you press as an input script.
`nes-test <rom> --input run.toml --frames N --png out.png` replays it headless. Loading a save
state or rewinding breaks the replay, and the script notes where.
