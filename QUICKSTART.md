# Crabapple: quick start

Crabapple is a cycle-accurate NES / Famicom emulator. It has its own library, with Recent and Favourites tabs.
It also has:
- a pause menu, save-state slots, rewind and run-ahead
- resume where you left off
- Game Genie cheats with a built-in cheat list
- settings and a developer bench

No BIOS is involved. Famicom Disk System images aren't supported.

This covers v1.0.0 (2026-10-06), the first stable release. The packages are on the GitHub release page, and the
Fruit Basket launcher installs it from its feed.

## Run it

- Windows: unzip, then double-click `crabapple.exe` or run it from a terminal.
- macOS (x64 and arm64 packages since v0.12.1; or build from source with
  `cargo build --release -p nes-frontend`): run `tar xzf crabapple-*.tar.gz`, then `./crabapple`.
  - The binary isn't notarised, so the first launch may need *System Settings › Privacy &
    Security › Open Anyway*.
  - There's no app bundle, so the Dock shows a generic icon.
- Linux: run `tar xzf crabapple-*.tar.gz`, then `./crabapple`. It needs ALSA (`libasound2`) and
  an X11 or XWayland display.

If you run it with no arguments, the library opens. Add your game folder in *Settings › System*: type or
paste the path and press Enter. Or give it on the command line:

```
crabapple --library "D:\Games\NES"
crabapple "D:\Games\NES\Some Game (USA).zip"   # play straight away (.nes, or a .zip holding one)
crabapple --scale 3 "Some Game.nes"            # a fixed 3x picture in a window that size
crabapple --slot 2 "Some Game.nes"             # start from save-state slot 2 (1-8)
crabapple --no-resume "Some Game.nes"          # start fresh, without the resume point
crabapple --fullscreen --exit-on-quit "Some Game.nes"   # for launchers and the couch
```

`--fullscreen` is a borderless window covering the display, for that run only. Nothing is saved. Off Windows,
it uses the remembered window size. `--exit-on-quit` makes the pause menu's QUIT close the program instead of
opening the library.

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
| Esc or P | pause menu (resume, save/load slot, cheats, reset, settings, bench, quit) |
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

In the library:
- Z plays and X ejects.
- F3 resumes the newest save state, and F2 opens the save states.
- F4 / Shift+F4 turn the **All / Recent / Favourites** tabs (gamepad: the shoulder buttons).
- F5 stars the selected game (gamepad: Y).
- Typing a letter searches.

## Cheats

*Pause menu › CHEATS*:
- CHEAT LIST (N) lists the cheats known for this game. They come from a built-in list of about 38,000
  (libretro-database, CC BY-SA 4.0, see `CHEATS-LICENSE.txt`). A switches one on or off, and Select/Start
  turn pages.
- ADD CODE takes a Game Genie code (6 or 8 letters) or a raw `AAAA:VV` / `AAAA?CC:VV`. Then it takes an
  optional name. You type both on the keyboard (Enter goes on, Esc goes back). A raw code on RAM holds that
  byte, and `+` chains several codes into one cheat.
- In the list, A switches a code on or off and Select pressed twice deletes it.

The codes a game uses are kept in `<rom stem>.cheats.toml` beside the ROM. They stay on across resets, state
loads and restarts.

## Resume and run-ahead

- Resume (*Settings › Saves*): quitting mid-game keeps your place. Next time you start the game from the
  library, it asks RESUME / START OVER. Set to Always, it resumes straight away. `--slot N` and `--no-resume`
  skip it, and the resume point is kept until the next quit.
- Run-ahead (*Settings › Sound & timing*): 1 or 2 frames makes the game answer your buttons sooner. The cost is
  running each frame twice or three times. VRC7 games' music may click.

## Accessories

The accessories are under *Settings › Saves · Accessories*.
- Zapper (controller port 2): aim with the mouse and click to fire. A right-click fires away from
  the screen, the same as pointing the gun away. Try Duck Hunt or Hogan's Alley.
- Four Score: players 3 and 4 use the third and fourth gamepads. They have no keyboard bindings.

## Picture

*Settings › Screen & sound* has:
- the picture size (whole-number scales);
- the overscan crop (8 lines at the top and bottom);
- the 8:7 pixel shape of an NTSC set;
- the filters: scanlines, frame blend, or **NTSC TV**. NTSC TV decodes a simulated composite signal, so you
  get colour bleed, fringes and dot crawl, as a TV showed them.

PAL and Dendy games run at their own speed with the PAL colour table.

## Where things are kept

- Game saves: `<rom>.sav` beside the ROM.
- Save states: eight slots per game, `<rom stem>.s1.state` … `.s8.state`, beside the ROM.
- Resume point: `<rom stem>.s9.state`, and cheats: `<rom stem>.cheats.toml`, beside the ROM.
- Settings: `settings.toml`, in plain TOML that's safe to edit:
  - Windows: `%APPDATA%\crabapple\settings.toml`
  - macOS: `~/Library/Application Support/crabapple/settings.toml`
  - Linux: `~/.config/crabapple/settings.toml`
- Library index, title pictures and the Recent list: the `crabapple/` folder in the user cache
  folder. Favourites and the last library tab are in `settings.toml`.

## Recording a play-through

`crabapple --record-input run.toml <rom>` writes the buttons you press as an input script.
`nes-test <rom> --input run.toml --frames N --png out.png` replays it headless. Loading a save
state or rewinding breaks the replay, and the script notes where.
