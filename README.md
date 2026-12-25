# DualMode

English | [Русский](README.ru.md)

A dual mode monitor is two monitors in one case: 4K at 240 Hz for everything, 1080p at 480 Hz (1K in the window below) for games. When the mode changes, Windows sees one monitor unplugged and another one plugged in, so your windows get moved and resized. DualMode switches the mode from Windows and then puts every window back.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/monitor-en-light.png">
  <img src="docs/monitor-en-dark.png" alt="DualMode window: monitors, the two modes and the list of games" width="860">
</picture>

## What it does

- **Switches the mode** from the tray icon, its window or the command line. On a PG27UCWM the picture is back about 3 seconds after the click, and the windows are in place 2 to 5 seconds later, depending on how fast the programs respond.
- **Puts windows back.** Place, size, order and focus are restored on the monitor that switched. Windows on the other monitors stay where they were, full screen video included.
- **Follows your games.** Add a game to the list: the fast mode turns on when it starts and off after it closes. While the game runs, DualMode does nothing at all, so it can't slow the game down.
- **Works with the monitor's own button.** Press it, and the windows still return.
- **Loads a picture profile** together with the mode on ASUS monitors that store them (MyFavorite, Customized Setting).

The interface is in English and Russian. It follows the Windows language, and there is a switch in the window.

## Monitors

DualMode recognizes the monitor by itself and takes the mode names from its data. Switching is harder: every maker has its own command for it, and some have none.

| Monitor | Switches on command | Tested |
| --- | --- | --- |
| ASUS ROG PG27UCWM | yes | yes |
| Other ASUS monitors that report Frame Rate Boost over DDC/CI, for example [PG32UCWM](https://github.com/whyshhnuv/Legion-display-control/blob/main/docs/research/asus-ddc-protocol.md) | yes, the same command | no |
| LG 45GX950A | yes, the command is known from [ColorControl](https://github.com/Maassoft/ColorControl/releases/tag/v10.4.0.0) | no |
| KTC M27P6S | yes, the command is known from [its control center](https://github.com/DenSwitch/KTC-M27P6S-Control-Center) | no |
| Any other | no, use the button on the monitor, windows return anyway | in a simulator |

If you own one of the untested monitors, please open an issue and tell whether it works.

Commands go over the video cable (DDC/CI), so DDC/CI has to be on in the monitor's menu.

## Install

1. Download the zip from [Releases](https://github.com/Friskes/DualMode/releases) and unpack it into a folder where it will stay. `C:\Program Files\DualMode` is the safest one: other programs can't replace files there.
2. Run `dualmode.exe` and agree to give it administrator rights. The files are not signed, so SmartScreen may warn about an unknown publisher.
3. If the window says that no dual mode monitor is found, switch the mode once with the button on the monitor.
4. In Windows display settings set up scale, refresh rate and position for each mode. Windows remembers them separately, because for it these are two different monitors.

Without administrator rights Windows doesn't let a program move the windows of programs that have them. The rights come from a Task Scheduler task called DualMode, which also starts the program at logon.

To update, choose Exit in the tray menu, replace the files and run `dualmode.exe` again. To remove everything, run `dualmode.exe uninstall` and delete the folder.

## Settings

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/settings-en-light.png">
  <img src="docs/settings-en-dark.png" alt="DualMode settings: windows, monitor profiles, PC startup" width="860">
</picture>

One setting lives only in `dualmode.ini`: `SkipArgs`. A game started with one of these command line keys is not treated as a game, which helps with editors and test runs.

The command line, for scripts:

```text
dualmode toggle     switch to the other mode
dualmode desktop    desktop mode: more pixels, lower refresh rate
dualmode game       fast mode: fewer pixels, higher refresh rate
dualmode status     current mode
dualmode exit       close the program
```

Mode commands wait until the switch is over. Exit code 0 means that the mode is on.

## Limits

- Windows fixes the scale of older programs when you log in. If the PC was started in 1080p, they stay blurry in 4K until a restart. DualMode can always start the PC in 4K, see the settings.
- Tested on Windows 10 22H2 with two monitors. One monitor is tested only in the simulator, Windows 11 not at all.
- With two dual mode monitors the main one is used.

## If your monitor doesn't switch

Usually the mode is one DDC/CI register. Save all registers in both modes with [ControlMyMonitor](https://www.nirsoft.net/utils/control_my_monitor.html), then open an issue with both files, the name of the monitor and `dualmode.log`. The commands are in [src/ddc.rs](src/ddc.rs).

## Build

Rust 1.100 or newer, MSVC toolchain. Comments in the code are in Russian.

```shell
cargo build --release
cargo test
cargo run --manifest-path sim/Cargo.toml
```

The last command runs the window logic on a simulated desktop. It goes through 55 scenarios in about a minute and doesn't need a dual mode monitor.

## License

[MIT](LICENSE)
