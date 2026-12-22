# Lapse

**English** | [Türkçe](README.tr.md) | Website: <https://canersin.github.io/Lapse/>

A replay recorder and clip editor for games on Linux and Windows, written in Rust.

Lapse keeps the last minutes of your screen in a buffer. Press a key, and that
buffer is saved as a clip, sorted into a folder for the game you were playing.
You can then trim it, export it for Discord or as a vertical video, or share
a link to it, all from the same window.

On Linux, recording is done by [gpu-screen-recorder](https://git.dec05eba.com/gpu-screen-recorder/about/),
which encodes on the graphics card, so the cost in frame rate is very small.
Lapse works on Wayland and X11. On Windows, Lapse captures the screen with
Windows Graphics Capture and encodes on the graphics card itself; see
[Windows](#windows).

![The Lapse home screen](docs/screenshots/01-home.png)

- [Features](#features)
- [Screenshots](#screenshots)
- [Installation](#installation)
- [First start](#first-start)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Command line](#command-line)
- [Settings](#settings)
- [Clip editor](#clip-editor)
- [Sharing](#sharing)
- [Voice trigger](#voice-trigger)
- [Discord status](#discord-status)
- [Automatic clips](#automatic-clips)
- [Dual GPU recording](#dual-gpu-recording)
- [How it works](#how-it-works)
- [Files and folders](#files-and-folders)
- [Troubleshooting](#troubleshooting)
- [Reporting problems](#reporting-problems)
- [Uninstalling](#uninstalling)
- [Building from source](#building-from-source)
- [License](#license)

## Features

- **Replay buffer** kept in RAM or on disk, from a few seconds up to an hour.
- **Hardware encoding** with H.264, HEVC or AV1 (VAAPI on AMD and Intel, NVENC on NVIDIA), with optional HDR.
- **Global shortcuts** that work in games on Wayland (through the GlobalShortcuts portal) and on X11, and on desktops without the portal (Sway, Hyprland) by reading the keyboard directly. Mouse side buttons can be shortcuts too.
- **Gamepad shortcut**: save a replay by holding a button combination on your controller.
- **Game detection**: Steam games are recognised by their app id, and each game gets its own clip folder and cover art. Games Lapse does not know can be added by hand. The library shows each game with its icon, taken from Discord's public list of games or, for games not on it, from Lutris; only the game's name is looked up, and icons are kept in `~/.cache/lapse/game-icons`.
- **Games-only mode**: the buffer runs only while a game is open.
- **Automatic clips** for Counter-Strike 2, Dota 2 and League of Legends, through the games' official interfaces.
- **Separate audio tracks** for desktop audio and microphone, and optionally one track per app (game, Discord, music), so you can mute or turn down each one later.
- **Microphone noise suppression** (Linux) and a microphone boost with a soft limiter.
- **Voice trigger**: say a word you recorded to save a clip, without pressing anything.
- **Clip editor** with a filmstrip timeline, undo, cutting out parts, speed and slow motion, freeze and rewind moments, fades, color and blur, text, stickers, image, video and sound overlays, an intro/outro card, microphone cleanup, and a volume for each audio track. Edits are kept for the next time you open the clip.
- **Exports**: lossless cut, exact cut, Discord (under 10 MB), vertical 9:16 (cropped or on a blurred fill), GIF and MP3.
- **Sharing** through a public link (Cloudflare tunnel), an upload link (catbox.moe or your own ShareX uploader), a Discord webhook or Streamable. Large clips are shrunk to fit first.
- **Discord status**: "Counter-Strike 2 with Lapse" with the game's cover on your profile.
- **Library** with cards that slide into place when the window changes size, game playlists you can drag into your own order (clips saved with no game open go to **Desktop**), search, favourites, notes and tags, rename, merging several clips into one, and an optional storage limit.
- **Audio sync** correction for setups where sound and picture drift apart.
- **Dual GPU recording**: play on one graphics card and encode on the other.
- **Self-healing recorder**: if gpu-screen-recorder crashes (driver reset, monitor unplugged), Lapse starts it again. A switched-off monitor is waited for, and if direct capture can't start (no password for it, as on Steam Deck) Lapse records through screen sharing instead.
- **Command line** for everything the shortcuts do, for scripts and window manager bindings.
- **Problem reports** from the window or `lapse report`: a report file with your system details and recent logs, and a prefilled GitHub issue.
- **New interface (beta)**: a card home page you can rearrange, where recent clips fill the space left free, a clip editor made of panels you can drag around, and the menu on any edge of the window.
- **Mini player**: a clip that is playing keeps playing small when you leave the editor. Drag it anywhere in the window; its picture-in-picture button moves it into a window of its own and back.
- **Zoom** the whole window like a browser: Ctrl and + / - / 0, or Ctrl and the mouse wheel. The level shows at the top for a moment and is kept.
- English and Turkish interface, palettes, your own theme color, or colors that follow your wallpaper or desktop accent.

## Screenshots

Trimming a clip: drag the start and end of the selection on the filmstrip while it plays. Under it, the buttons beside the two times move the start or end to where the video is, **Last 10 / 15 / 30 s** keeps the end of the clip, and **Whole clip** undoes the selection.

![Trimming a clip in the editor](docs/screenshots/trim-demo.gif)

The library, filtered by game, and the share menu.

![Browsing the clip library](docs/screenshots/library-demo.gif)

The settings tabs.

![Going through the settings](docs/screenshots/settings-demo.gif)

| | |
|---|---|
| ![Clip library](docs/screenshots/02-library.png) | ![Share menu](docs/screenshots/03-share-menu.png) |
| ![Clip editor](docs/screenshots/04-editor.png) | ![Recording settings](docs/screenshots/05-settings-recording.png) |
| ![Game settings](docs/screenshots/06-settings-games.png) | ![Audio settings](docs/screenshots/07-settings-audio.png) |
| ![About and problem reports](docs/screenshots/08-about.png) | |

## Installation

Lapse needs these programs at run time. The packages below pull them in for
you (the .deb, .rpm, AppImage and Flatpak have gpu-screen-recorder inside); with
the plain binary you install them yourself.

| Program | Needed for | Required |
|---|---|---|
| `gpu-screen-recorder` | Recording | Yes |
| `ffmpeg` (with `ffprobe`) | Trimming, exports, thumbnails | Yes |
| `xdg-desktop-portal` (with your desktop's backend) or `zenity` | File dialogs | Recommended |
| `cloudflared` | Public share links | No, Lapse downloads it the first time you share |

### Arch Linux and derivatives (AUR)

Two packages are available. Use an AUR helper such as `yay` or `paru`.

Compiled on your machine from the latest source:

```bash
yay -S lapse-git
```

Ready-made binary, no compiling:

```bash
yay -S lapse-bin
```

Updates come with your normal system update (`yay -Syu`).

### Debian, Ubuntu, Linux Mint, Pop!_OS (.deb)

Download `lapse_<version>-1_amd64.deb` from the
[releases page](https://github.com/canersin/Lapse/releases/latest), then:

```bash
sudo apt install ./lapse_<version>-1_amd64.deb
```

`apt` installs the dependencies listed in the package. gpu-screen-recorder is
not in the Debian and Ubuntu archives, so the package brings its own copy in
`/usr/lib/lapse`; a gpu-screen-recorder you install yourself is used instead.

### Fedora, openSUSE, Nobara (.rpm)

Download `lapse-<version>-1.x86_64.rpm` from the
[releases page](https://github.com/canersin/Lapse/releases/latest), then:

```bash
sudo dnf install ./lapse-<version>-1.x86_64.rpm
```

On openSUSE use `sudo zypper install ./lapse-<version>-1.x86_64.rpm`.

Fedora's own `ffmpeg-free` can't encode H.264 in software, so exports then always
use the GPU. For software exports too, switch to the full ffmpeg from
[RPM Fusion](https://rpmfusion.org/Configuration):
`sudo dnf swap ffmpeg-free ffmpeg --allowerasing`. The package brings its own
gpu-screen-recorder in `/usr/lib/lapse`; one installed on the system is used instead.

### Gentoo (compiled with make)

Download `lapse-<version>.ebuild` from the
[releases page](https://github.com/canersin/Lapse/releases/latest) and put it in
a local overlay:

```bash
sudo mkdir -p /var/db/repos/local/media-video/lapse
sudo cp lapse-<version>.ebuild /var/db/repos/local/media-video/lapse/
cd /var/db/repos/local/media-video/lapse
sudo ebuild lapse-<version>.ebuild manifest
sudo emerge --ask media-video/lapse
```

Portage downloads the source and the Rust crates and compiles Lapse.

If you have not set up a local overlay yet, see
[the Gentoo wiki](https://wiki.gentoo.org/wiki/Creating_an_ebuild_repository).

Or build it with the install script, from the source tarball
(`lapse-<version>-source.tar.gz` on the releases page) or a git clone:

```bash
tar xzf lapse-<version>-source.tar.gz
cd lapse-<version>
./install.sh
```

It checks for Rust, `pkg-config` and ALSA first and prints the `emerge` command
for anything missing, builds Lapse, and installs it into `~/.local` for your
user. For every user, build as yourself and then run `sudo ./install.sh --no-build`
(installs into `/usr/local`). gpu-screen-recorder is in the GURU overlay:

```bash
sudo eselect repository enable guru
sudo emaint sync -r guru
sudo emerge --ask media-video/gpu-screen-recorder
```

To build by hand with `make` instead (on Gentoo or any other system):

```bash
git clone https://github.com/canersin/Lapse.git
cd Lapse
make
sudo make install          # to /usr/local
```

Without `sudo`, `make install` installs to `~/.local` for your user only.
`make uninstall` removes it again (use the same `sudo` or not as for install).

### musl systems (Alpine, Void musl)

The ready-made packages need glibc, so on musl Lapse is built from source.
Install the build tools and the libraries the window loads.

Alpine:

```bash
sudo apk add cargo pkgconf alsa-lib-dev make libxkbcommon-x11 ffmpeg
```

Void musl:

```bash
sudo xbps-install cargo pkg-config alsa-lib-devel make libxkbcommon-x11 ffmpeg gpu-screen-recorder
```

Then build and install it for your user:

```bash
git clone https://github.com/canersin/Lapse.git
cd Lapse
./install.sh
```

Rust from your distribution or from [rustup](https://rustup.rs) both work.
Alpine doesn't package gpu-screen-recorder; build it from
[its source](https://git.dec05eba.com/gpu-screen-recorder/about/), or use the
Flatpak, which includes it.

### NixOS and Nix

Run it once without installing:

```bash
nix run github:canersin/Lapse
```

Install it into your profile:

```bash
nix profile install github:canersin/Lapse
```

On NixOS, add the flake to your system configuration:

```nix
{
  inputs.lapse.url = "github:canersin/Lapse";

  outputs = { nixpkgs, lapse, ... }: {
    nixosConfigurations.myhost = nixpkgs.lib.nixosSystem {
      modules = [
        ({ pkgs, ... }: {
          environment.systemPackages = [ lapse.packages.${pkgs.system}.default ];
          programs.gpu-screen-recorder.enable = true;
        })
      ];
    };
  };
}
```

`programs.gpu-screen-recorder.enable` gives gpu-screen-recorder the capability
it needs to capture the screen without asking for a password each time.

### Flatpak

Download `Lapse-<version>-x86_64.flatpak` from the
[releases page](https://github.com/canersin/Lapse/releases/latest), then:

```bash
flatpak install --user ./Lapse-<version>-x86_64.flatpak
flatpak run io.github.canersin.Lapse
```

gpu-screen-recorder is included in the Flatpak, and ffmpeg comes with its runtime.

Installed this way (`--user`), Lapse records through screen sharing and asks you
to pick a screen once. To record the screen directly, without the dialog, install
it for the whole system and allow it once (asks for your password):

```bash
sudo flatpak install --system ./Lapse-<version>-x86_64.flatpak
mkdir -p ~/.local/share/gpu-screen-recorder
sudo /var/lib/flatpak/app/io.github.canersin.Lapse/current/active/files/bin/kms-server-proxy setup-gsr-ui $HOME
```

Steam's Gaming Mode on handhelds that don't run SteamOS (Legion Go or ROG Ally
with CachyOS or Bazzite) doesn't record correctly yet; Desktop Mode works.

Up to 2.2.1 the Flatpak was called `com.canersin.Lapse`. To move your settings and
remove the old one:

```bash
cp -rn ~/.var/app/com.canersin.Lapse/. ~/.var/app/io.github.canersin.Lapse/
flatpak uninstall com.canersin.Lapse
```

### AppImage

Download `Lapse-<version>-x86_64.AppImage` from the
[releases page](https://github.com/canersin/Lapse/releases/latest), then:

```bash
chmod +x Lapse-<version>-x86_64.AppImage
./Lapse-<version>-x86_64.AppImage
```

It starts the recording service and opens the window. It runs on any
distribution with glibc 2.35 or newer (Ubuntu 22.04, Debian 12 and later);
ffmpeg must be installed on the system. gpu-screen-recorder comes inside (one
installed on the system is used instead). On Wayland that copy has no standing
permission to read the screen directly, so it may ask for your password, or Lapse
records through screen sharing and asks you to pick a screen. On musl systems
(Alpine, Void musl) build from source (see above) or use the Flatpak.

### Plain binary (any distribution)

Download `Lapse-<version>-x86_64.tar.gz` from the
[releases page](https://github.com/canersin/Lapse/releases/latest), then:

```bash
tar xzf Lapse-<version>-x86_64.tar.gz
cd Lapse-<version>-x86_64
./install.sh
```

This installs Lapse for your user into `~/.local/bin`, with a menu entry and
icon. Run it with `sudo` to install for every user into `/usr/local/bin`.
Make sure `~/.local/bin` is in your `PATH`.

### Windows

Download `Lapse-<version>-setup.exe` from the
[releases page](https://github.com/canersin/Lapse/releases/latest) and run it.
The installer asks for English or Turkish, can start Lapse when you log in, and
brings its own copy of ffmpeg. `Lapse-<version>-setup.exe /S` installs without
questions.

- Needs Windows 10 or 11 and a graphics card with a hardware video encoder (NVIDIA, AMD or Intel). H.264 always works; HEVC and AV1 are offered when the card supports them.
- The exe is not signed yet, so SmartScreen may warn about an unknown publisher. Click **More info** > **Run anyway**.
- No yellow border around the screen while recording. Windows 11 lets Lapse turn it off; on Windows 10 Lapse copies the screen with Desktop Duplication, which has none. Where that can't be used (on some laptops the screen is wired to the other graphics card), Windows 10 still shows the border; it is never in your clips.
- If the PC can't record at the chosen frame rate for about 10 seconds, Lapse halves it (60 to 30 FPS) so clips stay smooth, says so once, and tries the full rate again later.
- Separate app tracks need Windows 10 version 2004 or newer. On older builds the whole output device is recorded.
- Not on Windows: microphone noise suppression and [Dual GPU recording](#dual-gpu-recording).

Uninstall it from Settings > Apps, like any other program. Your clips and
settings are kept.

### Which one should I pick?

- Your distribution has a package above (AUR, .deb, .rpm, Gentoo, Nix): use it. Updates then come with the rest of your system.
- Alpine, Void musl or another musl system: build from source with `./install.sh`.
- You want it sandboxed: Flatpak.
- You want one file and nothing installed: AppImage.
- Anything else: the plain binary.

## First start

Start Lapse from your application menu, or run:

```bash
lapse start
```

This starts the background service (the daemon) and opens the window. On the
first start a short setup asks for the language, the quality and buffer length,
and shows your shortcuts. Closing the window does not stop recording; Lapse keeps running in the
tray. The tray menu has **Show Lapse**, **Save Replay Now**,
**Start / Stop Recording**, **Open Clips Folder** and **Quit Lapse**.

On Wayland, GNOME and KDE ask once whether Lapse may use global shortcuts.
Accept, or the keys will only work while the Lapse window has focus.

Lapse starts by itself when you log in. You can turn this off under
Settings > Autostart.

Drag the sidebar's right edge to make it wider or narrower. The button in its
top-left corner shrinks it to icons and back; dragging the edge almost shut does
the same. Lapse remembers the width.

## Keyboard shortcuts

### Recording (global, work inside games)

| Shortcut | Action |
|---|---|
| `F10` | Save the replay buffer as a clip |
| `F9` | Start or stop a manual recording. Stopping it turns the replay buffer back on if it was running |
| `Shift+F10` | Save only the last 30 seconds (length can be changed) |
| `Ctrl+F10` | Take a screenshot (PNG) of the recorded monitor |
| `Shift+F9` | Mark this moment; the mark shows on the timeline of the saved clip |

All of them can be changed under Settings > Hotkeys. Click **Change Key**,
then press the new combination. `Ctrl`, `Alt`, `Shift` and `Super` can be
combined with any key. The last three shortcuts can be turned off together
with **More shortcuts**. `Pause` and `Scroll Lock` can't be pressed there; pick
them from the buttons that show up while Lapse waits for a key.

**Double press**: turn on **Double press** under Settings > Advanced > Hotkeys,
then click **×2** next to a shortcut to fire it by pressing its key twice
quickly. One key can do two things that way, for example `Pause` saves
the last 30 seconds and `Pause` twice saves the whole replay. When one press of
the key does something too, that action waits a third of a second for a
possible second press. Pick a key games don't use: both presses still reach the
game when Lapse reads the keyboard directly. On the command line:
`lapse bind save Double+Pause`.

A gamepad can save the replay too (default: hold **Select + R3**). Turn it on
under Settings > Hotkeys > Gamepad. Reading the controller needs your user to
be in the `input` group:

```bash
sudo usermod -aG input $USER
```

Log out and in again afterwards.

### Shortcuts on Sway, Hyprland and other Wayland desktops

On X11 desktops (XFCE, Cinnamon, MATE...) shortcuts work everywhere. KDE
Plasma and GNOME 48+ ask once whether Lapse may use them. If that question
was dismissed, set the keys yourself under System Settings > Keyboard >
Shortcuts > Lapse (KDE) or Settings > Keyboard > Keyboard Shortcuts (GNOME).
Lapse's Hotkeys settings show a note with a button when KDE hasn't allowed
them.

Sway, Hyprland, niri, river and similar desktops don't pass shortcuts on to
apps. There Lapse turns on **Read the keyboard directly** by itself when it
can read `/dev/input`; it only compares keys with your shortcuts and stores
nothing. If it can't, add yourself to the `input` group as above, then log
out and in. Without that, shortcuts still work while a game (an X11/Proton
window) or Lapse itself is in front.

You can also bind keys in the desktop's own config to Lapse commands; see
[Command line](#command-line) for examples.

### Window keys

| Shortcut | Action |
|---|---|
| `Ctrl` and `+` / `-`, or `Ctrl` and the mouse wheel | Make everything in the window larger or smaller |
| `Ctrl+0` | Back to 100% |

### Clip editor keys

| Key | Action |
|---|---|
| `Space` or `K` | Play / pause |
| `Left` / `Right` | Back / forward 5 seconds (with `Shift`: 1 second) |
| `J` / `L` | Back / forward 10 seconds |
| `,` / `.` | Previous / next frame |
| `Up` / `Down` | Volume |
| `M` | Mute |
| `0` to `9` | Jump to 0% to 90% of the clip |
| `Home` / `End` | Jump to the start / end |
| `I` / `O` (or `[` / `]`) | Set the start / end of the selection |
| Mouse back / forward buttons | Leave the editor, or go to the previous / next page |
| `Ctrl+Z` / `Ctrl+Y` | Undo / redo (`Ctrl+Shift+Z` redoes too) |
| `Delete` | Remove the selected text, sticker or overlay (or the red trash button on its corner, or right-click > Delete) |
| `Ctrl+V` | Add a copied image, video or sound file |
| `F` or double-click | Fullscreen (`Esc` leaves it) |

## Command line

Every command talks to the running daemon. Start it first with `lapse start`.

| Command | What it does |
|---|---|
| `lapse start` | Start the daemon and open the window |
| `lapse start --no-gui` | Start only the daemon |
| `lapse stop` | Stop the replay buffer or the recording (the daemon keeps running) |
| `lapse replay` | Start the replay buffer again |
| `lapse record` | Start a normal recording |
| `lapse gui` | Open the window (brings it to the front if it is already open) |
| `lapse clip` | Save the replay buffer (same as `F10`) |
| `lapse save-last [seconds]` | Save only the last seconds, e.g. `lapse save-last 30` |
| `lapse screenshot` | Save a PNG of the recorded monitor |
| `lapse mark` | Mark this moment for the next saved clip |
| `lapse status` | Show whether the daemon runs, what it records, and any share link |
| `lapse clips` | List saved clips (`--json` for scripts) |
| `lapse info <clip>` | Length, size and audio tracks as JSON |
| `lapse rename <clip> <name>` | Rename a clip |
| `lapse delete <clip>` | Delete a clip |
| `lapse favorite <clip>` | Mark a clip as a favourite |
| `lapse export <clip> <s> <e> [fast\|precise\|discord\|web]` | Cut a clip from `<s>` to `<e>` seconds. Options: `--crop 9:16\|1:1\|16:9`, `--text T`, `--text-pos top\|middle\|bottom`, `--volume TRACK=0..2`, `--normalize`, `--speed 0.5..4`, `--cut FROM-TO` (repeatable), `--blur light\|strong` |
| `lapse frame <clip> <s> [width]` | Print one JPEG picture of the clip at `<s>` seconds |
| `lapse preview <clip>` | Make a small copy for quick playback |
| `lapse upload <clip> [<s> <e>] [options]` | Upload to catbox.moe (or your own uploader) and print the link |
| `lapse discord <clip> [<s> <e>] [options]` | Send a clip to the Discord webhook from the settings |
| `lapse streamable <clip> [<s> <e>] [options]` | Upload to Streamable and print the link |
| `lapse shrink [--dry-run]` | Shrink clips older than the set days now (or only list them) |
| `lapse share [clip]` | Get a public link for a clip (the newest one if none is given) |
| `lapse reload` | Make the daemon re-read the configuration file |
| `lapse config` | Print the configuration file and its path |
| `lapse open-config` | Open the configuration file in `$EDITOR` |
| `lapse list-keys` | List key names that can be used for shortcuts |
| `lapse hotkeys` | Show the shortcuts |
| `lapse bind <save\|record\|short\|screenshot\|marker> <key>` | Change a shortcut, e.g. `lapse bind save Mouse4` for a mouse side button, `lapse bind save Double+Pause` for a double press, or `none` to clear it |
| `lapse state` | Recorder state and the main settings as JSON |
| `lapse set <setting> <value>` | Change one of those settings (`replay_seconds`, `preset`, `mic`, ...) |
| `lapse doctor` | Check GPU, audio, init system and tools, and print what is missing |
| `lapse gpus` | Show the graphics cards and the dual GPU setup |
| `lapse run -- <command>` | Start a game on the game GPU (see [Dual GPU recording](#dual-gpu-recording)) |
| `lapse uninstall` | Remove the autostart entry (keeps clips and settings) |
| `lapse help` | Show this list |

The commands make it easy to bind Lapse in a window manager. For example in
Hyprland:

```
bind = , F10, exec, lapse clip
bind = SHIFT, F10, exec, lapse save-last 30
```

or in Sway:

```
bindsym F10 exec lapse clip
```

## Settings

Settings has two views. **Basic** shows what most people need: quality, replay
length, what to record (everything or only games), microphone, clips folder,
launch on login, the main shortcuts, automatic clips, what happens when a clip
is saved, and language. **Advanced** has everything, grouped in the tabs below.
When you change something in an Advanced card, that card shows on the Basic
page too; **Remove from Basic** under it takes it off again. Changes are saved
and applied by themselves a moment after you stop.

### Recording

- **Quick quality**: Light, Balanced, High, Ultra or Custom. Each sets the codec quality, bitrate and frame rate together, and shows how much memory the buffer will use.
- **Replay buffer storage**: RAM is fastest. Disk saves memory, which helps with long or 4K buffers.
- **HDR**: record 10-bit HEVC or AV1. Only useful when HDR is on for your monitor; HDR clips look pale on normal screens and on many websites.
- **Graphics card**: which GPU captures and encodes. **Auto** uses the card your monitor is connected to.
- **Video codec**: AV1 gives the best quality for the size, HEVC is widely supported, H.264 plays everywhere.
- **Quality and bitrate**: a fixed bitrate profile, or constant quality.
- **Maximum bitrate**: the encoder never goes above this. Calm scenes use less, so clips are usually smaller.
- **Buffer duration**: how many seconds the replay buffer holds (up to 3600).
- **Frame rate**: up to 500 FPS.
- **Monitor**: which screen to record. **Auto** follows the focused screen.
- **Advanced**: [Dual GPU recording](#dual-gpu-recording). Not needed on most systems.
- **When a clip is saved**:
  - **Play a sound**: a short shutter sound. **Choose file...** sets your own sound (ogg, wav, mp3 or flac, cut after 4 seconds); **Reset** goes back to the shutter. On Windows the notification then makes no sound of its own, so you hear one sound, not two.
  - **Show a notification**: shows the clip name with **Open** and **Trim** buttons.
  - **Clear the buffer after saving**: off means two saves close together share footage; on means each clip only has what happened since the last save.

### Games

- **What to record**: **Desktop** keeps the buffer running all the time. **Games only** starts it when a game opens and stops it on the desktop.
- **Your games**: add games Lapse does not recognise. **Detect by** is any word from the game's process name, command line or window title. Each game can have its own frame rate and bitrate (0 means use the Recording settings).
- **Auto clips**: see [Automatic clips](#automatic-clips).

### Audio

- **Desktop output**: the device whose sound is recorded.
- **Microphone**: the input device, or None.
- **Noise suppression** (Linux): removes keyboard, fan and background noise from your microphone with RNNoise. Lapse adds a microphone called "Virtual-Microphone"; pick it in Discord or games too, or turn on **Use as default microphone** so every app hears the cleaned-up voice.
- **Microphone boost**: makes your voice louder in clips, with a soft limiter so it does not clip.
- **Separate tracks**: desktop sound and microphone become two audio tracks, so you can mute your voice later. With more than one track, the first one holds all of them mixed, so video players, browsers and Discord (which play only the first track) hear everything; Lapse's editor works with the separate ones. The tracks' names are written into the video, so players show them and no extra file sits next to your clips.
- **Separate app audio**: chosen apps (for example the game, Discord and Spotify) each get their own track, so you can mute or turn one down in the editor. **Find apps automatically** gives the apps that play sound their own tracks: the ones playing when the buffer starts and the ones heard most recently, six in all unless more are playing. Another app is in the desktop track until the next save, then gets its own. Applies to new clips.
- **Never record**: apps whose sound is left out of every track.
- **Audio sync**: if sound arrives before or after the picture in your clips, shift it here (in milliseconds). **Measure from the last clip** compares loud sounds with sudden changes on screen and suggests a value; it works best with gunshots or explosions.

### Hotkeys

- The recording shortcuts listed under [Keyboard shortcuts](#keyboard-shortcuts), and the length used by **Save the last seconds**.
- **Clips folder**: where clips are saved, in a folder per game and one named Desktop for clips saved with no game open. Default: `~/Videos/Lapse`.
- **Gamepad**: on/off and which button combination saves.
- **Shortcut system**: **Auto** uses the Wayland portal when available and X11 otherwise. Force one of them if shortcuts do not work.
- **Read the keyboard directly**: for desktops that never pass shortcuts on (see [Shortcuts on Sway, Hyprland and other Wayland desktops](#shortcuts-on-sway-hyprland-and-other-wayland-desktops)).
- **Voice trigger**: see [Voice trigger](#voice-trigger).

### Services

- **Launch on login**: starts Lapse from your desktop's autostart (`~/.config/autostart/lapse.desktop`), inside the session, so it can reach the screen. Window managers that don't run autostart entries (Hyprland, sway) need `exec lapse --daemon` in their config.
- **Storage limit**: delete the oldest clips when the folder grows past a size. Off by default. Starred clips are never deleted.
- **Discord**:
  - **Show on my profile**: while a game is open, your Discord status reads "Counter-Strike 2 with Lapse", with the game's cover and the Lapse logo. Off by default. See [Discord status](#discord-status).
  - **Webhook link**: used by **Send to Discord**. It is stored only in your configuration file.
- **Streamable**: your Streamable email and password, for **Upload to Streamable**. **Check** tests them. They are stored in `~/.config/lapse/streamable.json`, readable only by you. If you signed up with Google or Facebook you have no Streamable password; set one with "Forgot password" on streamable.com, or use **Upload in browser**.

### Appearance

- **Language**: English or Turkish.
- **Colour palette** for the window, or **Your own color**: pick any color and the theme is made from it, always readable.
- **Wallpaper color**: the theme is made from the main color of your wallpaper and changes with it. Found on KDE, GNOME (and Budgie, Pantheon), Cinnamon, MATE, XFCE, LXQt, LXDE, COSMIC, Windows, and with pywal, swww/awww, swaybg, hyprpaper, wpaperd, nitrogen and feh. Slideshows and video wallpapers are not followed. Where the wallpaper is not found, **Choose picture…** uses a picture you pick.
- **System accent color**: the theme follows your desktop's accent color (the desktop portal, KDE, qt6ct/qt5ct, gtk.css, GNOME, Windows) and changes with it.
- **New interface (beta)**: the card home page and the clip editor made of panels. On the home page, **Edit** lets you drag the cards: drop one on another card's left or right side to put them in one row (up to three), or above or below it for a row of its own. In the editor, drag a panel's tab to move it, put panels side by side or stack them. **Menu position** puts the menu on any edge of the window.
- **Springy animations** and how much they **Bounce**.
- **Keep playing after the editor**: a playing clip keeps going **In a corner** of Lapse or **In a window** of its own, or **Off**.

### Updates

- **Check on startup**: look for a new release when the window opens.
- **Check for updates**: check now.

A new release shows a banner on the home page. **Skip this version** hides it until the next release.

### Advanced

- **Sharing and privacy**: whether Lapse may fall back to third-party SSH tunnels (localhost.run, serveo.net) when Cloudflare fails.
- **Diagnostics and logs**: open the daemon, recorder and window logs, and **Report a bug** (see [Reporting problems](#reporting-problems)).

## Clip editor

Click a clip in the library to open it. Your edits (selection, cuts, videos, effects, text and media, crop, cover) are saved under the config folder and come back when you reopen the clip.

The new interface (beta) turns the editor's preview, timeline and export into panels you can drag, split and stack by their tabs. The layout is saved.

**Ctrl+Z** undoes and **Ctrl+Y** redoes, one step per finished edit. Arrow keys seek, Shift+arrows step 1 s. Pasting a file with **Ctrl+V** or dropping one on the window adds it: videos go in at the playhead, pictures on top, sounds under.

### Cutting and timing

The timeline is a filmstrip with the clip's loudness over the lower part. Drag the handles to select a part, or drag a cut edge to change it. **Find highlights** marks the loudest moments. In Counter-Strike 2 and Dota 2 with auto clips on, every kill gets a mark; **Keep only the kills** cuts out everything except 4 s before and 2 s after each one. **Keep only around my marks** does the same with your own marks.

The Effects panel lists cuts and videos in clip order, then speed, then fades. To cut out a boring part, go to where it starts, press **Start cut here**, then go to where it ends. **Put a video in its place** plays a video for exactly the cut's length, with Sound: Clip or Video. **Speed of the whole clip** changes all of it; **Slow motion for a moment** slows only the part between where you press it and where you end it, and can **Ease in and out**. **Freeze and rewind** stops the picture at the playhead for a moment or plays the last seconds backwards. **Soft transitions** puts a short fade through black where parts meet. The wheel zooms the timeline around the pointer, Shift+wheel slides it.

**Start and end** fades the picture and sound to and from black. **Motion blur** blends frames. **More** holds brightness, contrast and saturation. **Preview the result** renders a quick copy and plays it.

### Picture

**Crop** keeps only part of the picture. **Hide an area** blurs a rectangle you move and size over the video. **Use as cover** makes the frame at the playhead the clip's library picture. **Save frame** writes that frame as a PNG next to the clip.

### Sound

The Sound panel has a row per track (desktop, microphone, each app on its own track), or faders side by side in a narrow window. **Even out loudness** normalizes volume so every clip is about the same level. **Clean up mic noise** removes hum and keyboard noise from the microphone in the saved clip. Sounds you add have **Auto volume**: the game drops to 35 % while they play and they drop while the mic picks up talking.

### Text, stickers and media

**Add text**, **Add image**, **Add video** and **Add sound** put an overlay on the clip with its own start, end, position, size and opacity. Stickers (arrow, circle, cross, heart, star, exclamation and six emoji in four colours) are added as pictures. An intro or outro card: your name and/or logo: can go 2 s before and/or after the clip.

### Export

| Preset | Result |
|---|---|
| Fast | Lossless stream copy. Instant, but the cut can land up to about 2 seconds off (on the nearest keyframe). |
| Precise | Re-encoded, cut on the exact frame. |
| Discord | Re-encoded to fit Discord's 10 MB limit. |
| TikTok & Shorts | 9:16 format for Shorts, Reels and TikTok. Crop to fit, or a **Blurred background** that keeps the whole picture in the middle over a blurred copy. A clip edited in this format opens in it again; picking another format takes the 9:16 frame away. |
| GIF | Animated GIF, no audio. |
| MP3 | Audio only. |

**Save clip** exports the selection. **Share** puts the file on the clipboard to paste into Discord, uploads it to catbox.moe or your own uploader and copies the link, sends it to Discord or Streamable, or copies the file path.

A playing clip keeps going after you close the editor, in a corner of Lapse or in its own window (Settings), with play/pause, open in the editor and close.

## Sharing

**Share** on a clip offers three ways:

- **Public link (Cloudflare proxy)**: Lapse serves the clip from your computer and opens a Cloudflare tunnel to it. Anyone with the link can watch it while Lapse runs; nothing is uploaded to a server. This uses Cloudflare's `cloudflared`. If it isn't installed, Lapse downloads the official release from GitHub the first time you share (about 40 MB), checks it against the published SHA-256, and keeps it in `~/.local/share/lapse/bin`. A copy from your package manager is used instead when there is one.
- **Send to Discord**: uploads the clip to the channel of your webhook. Clips over 10 MB are first shrunk with the Discord preset. If a webhook is set, public links are also posted there.
- **Upload to Streamable**: uploads the clip to your Streamable account and copies the link. Clips over 250 MB are shrunk first. Streamable takes clips up to 10 minutes; trim longer ones first.

Shrunk copies are made in a temporary folder and deleted after sending, so
sharing never adds files to your clips folder. Use **Save clip** in the editor
when you want to keep a copy.

To make a webhook in Discord: Channel settings > Integrations > Webhooks >
New Webhook > Copy Webhook URL. Paste it under Settings > Services > Discord.

## Voice trigger

Save a clip by saying a word, for example "clip it". Settings > Hotkeys >
Voice trigger > **Set up** asks you to say your word a few times, then lets you
test it. **Sensitivity** sets how close a match has to be. The word is matched
on your computer; no sound leaves it.

`lapse voice-test 15` listens for 15 seconds and prints the microphone level
and every match, which helps when the trigger does not react.

## Discord status

With Settings > Services > Discord > **Show on my profile** on, Lapse tells
the Discord app on your computer what you are playing:

- The status line and the member list read "Counter-Strike 2 with Lapse".
- The profile card shows the game's cover with the Lapse logo in its corner, how long you have been playing, and how many clips you saved in this game.
- A **Get Lapse** button that opens the Lapse GitHub page can be turned off under the same setting.
- Nothing is shown while no game is open.

This goes through Discord's local connection on your computer; no account
or token is involved on Lapse's side. The Discord app (native, Flatpak, Snap
or Vesktop) must be running. To find the cover, Lapse looks the game's name up
in Steam, in Discord's public list of games (kept for a week) and on Lutris;
nothing else is sent.

## Automatic clips

Lapse can save clips by itself in **Counter-Strike 2**, **Dota 2** and
**League of Legends**. For the Valve games it uses Game State Integration, the
official interface Valve provides for tournament overlays and tools: the game
sends its state to Lapse. For League of Legends it reads the game's official
Live Client Data API on your own computer. Nothing is injected into any game.

1. Open Settings > Games > Auto clips and turn the game on.
2. Click **Connect**. Lapse writes a small configuration file into the game folder.
3. Restart the game if it was running.

Dota 2 also needs the launch option `-gamestateintegration`
(Steam > Dota 2 > Properties > Launch options).

When the card shows **Receiving live data**, clips save themselves:

- **Counter-Strike 2**: after a round where you reach the chosen number of kills (2, 3, 4 or Ace). The clip runs until the next round begins, so the end of the round is in it, and never ends sooner than 8 seconds after your last kill. Kills after the round is decided (exit frags) are marked but do not start a new clip.
- **Dota 2**: after a multi-kill (Double, Triple, Ultra or Rampage). The clip runs until the fight is over.
- **League of Legends**: after a multi-kill (Double to Penta). League needs no **Connect**; the card shows **Receiving live data** once a match is running.

**Before the first kill** sets, for each game, how much of the build-up is kept
(5 to 30 seconds). Clips are named after the map or hero and the kills, for
example `dust2_3K` or `axe_Triple_Kill`.

## Dual GPU recording

gpu-screen-recorder always captures and encodes on the card your monitor is
plugged into. To play on one card and record on another:

1. Plug your monitor into the card that should record (the encoder GPU).
2. Under Settings > Recording > Advanced, turn on **Dual GPU recording** and pick the game GPU and the encoder GPU.
3. Start games on the game GPU. In Steam, set the game's launch options to:

   ```
   lapse run -- %command%
   ```

   This sets `DRI_PRIME` and `MESA_VK_DEVICE_SELECT` for the game. Frames reach the encoder GPU over PCIe (PRIME).

Run `lapse gpus` to check the setup.

## How it works

Lapse is one program that runs in two roles.

**The daemon** (`lapse --daemon`, started by `lapse start`) runs in the
background:

- It starts gpu-screen-recorder in replay mode, which keeps the last N seconds of encoded video in RAM or on disk. Nothing is written as a file until you save.
- It listens for shortcuts: the Wayland GlobalShortcuts portal, X11 key grabs, and gamepads through `/dev/input`.
- When you save, it sends gpu-screen-recorder a signal, which writes the buffer to a file. Lapse then trims it to the exact length you asked for, applies the audio sync shift, renames it, moves it into the game's folder, makes a thumbnail, plays the sound and shows the notification.
- It watches running processes and Steam to know which game is open, and restarts gpu-screen-recorder if it stops unexpectedly.
- It serves Game State Integration data for automatic clips on a local port.
- The tray icon lives here. It is a StatusNotifierItem with a symbolic icon, so the panel draws it in its own colours like the other tray icons.

**The window** (`lapse gui`) is a separate process that talks to the daemon
over a Unix socket (`$XDG_RUNTIME_DIR/lapse.sock`). Closing it never stops
recording. Only one window is open at a time; starting it again brings the
open one to the front.

Trimming and exports run `ffmpeg`. A Fast export copies the video stream
without re-encoding, which is why it is instant and lossless.

## Files and folders

| Path | Contents |
|---|---|
| `~/Videos/Lapse/` | Clips, in one folder per game (can be changed) |
| `~/Videos/Lapse/.thumbnails/` | Thumbnails and markers |
| `~/.config/lapse/config.toml` | Settings |
| `~/.local/state/lapse/daemon.log` | What the background service did |
| `~/.local/state/lapse/recorder.log` | gpu-screen-recorder output, useful when recording fails |
| `~/.local/state/lapse/gui.log` | Errors from the window, including crashes |
| `~/.local/state/lapse/lapse-report.txt` | The last report made with **Report a bug** or `lapse report` |
| `$XDG_RUNTIME_DIR/lapse.sock` | Socket between the window, the CLI and the daemon |

The configuration file can be edited by hand. Run `lapse reload` afterwards.
If it can't be read, the window shows a red bar with the line that is wrong and
Lapse uses the defaults until it is fixed.

On Windows, settings are in `%APPDATA%\lapse\lapse\config\`, logs and the
report in `%LOCALAPPDATA%\lapse\lapse\data\`. The Flatpak keeps them under
`~/.var/app/io.github.canersin.Lapse/`.

## Troubleshooting

Start with:

```bash
lapse doctor
```

It checks the graphics card, audio devices, init system and required tools,
and tells you what is missing.

- **Nothing is recorded**: look at `~/.local/state/lapse/recorder.log` (Settings > Advanced > **Open Log**). Check that `gpu-screen-recorder` is installed and can run on your card.
- **Shortcuts do nothing in games on Wayland**: you may have declined the portal prompt. Allow Lapse in your desktop's shortcut settings, or bind `lapse clip` in your compositor (see [Command line](#command-line)).
- **Shortcuts do nothing on Hyprland, Sway or other wlroots compositors**: these have no GlobalShortcuts portal for most setups. Bind the CLI commands in the compositor's configuration.
- **Sound is early or late in clips**: Settings > Audio > Audio sync.
- **The gamepad shortcut does nothing**: your user must be in the `input` group (see [Keyboard shortcuts](#keyboard-shortcuts)).
- **Auto clips do nothing**: the card must say **Receiving live data**. Restart the game after **Connect**; Dota 2 also needs `-gamestateintegration`.
- **Something else**: [report it](#reporting-problems). The report has the logs we need.

## Uninstalling

First remove the autostart entry:

```bash
lapse uninstall
```

Then remove the program the same way you installed it:

| Installed with | Remove with |
|---|---|
| AUR | `yay -R lapse-git` or `yay -R lapse-bin` |
| .deb | `sudo apt remove lapse` |
| .rpm | `sudo dnf remove lapse` |
| Gentoo | `sudo emerge --deselect media-video/lapse && sudo emerge --depclean` |
| Nix | `nix profile remove lapse`, or remove it from your NixOS configuration |
| Flatpak | `flatpak uninstall io.github.canersin.Lapse` |
| AppImage | Delete the file |
| `install.sh` | `./uninstall.sh` from the same folder (`sudo` for a system install; `--purge` also deletes settings) |
| `make install` | `make uninstall` (with `sudo` if you installed with it) |

Moving from `install.sh` to a package? Remove the old copy first. Otherwise the
menu entry and the `lapse` command keep starting the old one from `~/.local`.

Your clips and settings are kept. Delete `~/Videos/Lapse` and
`~/.config/lapse` to remove them too.

## Building from source

You need Rust (stable, through [rustup](https://rustup.rs) or your
distribution), `pkg-config`, and the development files for ALSA:

| Distribution | Command |
|---|---|
| Arch | `sudo pacman -S --needed rust pkgconf alsa-lib` |
| Debian / Ubuntu | `sudo apt install cargo pkg-config libasound2-dev` |
| Fedora | `sudo dnf install cargo pkgconf alsa-lib-devel` |
| Gentoo | `sudo emerge --ask dev-lang/rust media-libs/alsa-lib` |
| Alpine | `sudo apk add cargo pkgconf alsa-lib-dev make libxkbcommon-x11` |
| Void | `sudo xbps-install cargo pkg-config alsa-lib-devel make libxkbcommon-x11` |

It builds on glibc and on musl. Then:

```bash
git clone https://github.com/canersin/Lapse.git
cd Lapse
cargo build --release
./target/release/Lapse start
```

`make` builds the same way, and `make install` installs it (see
[Gentoo](#gentoo-compiled-with-make)). `cargo test` runs the tests.

The package recipes:

| File | What it is |
|---|---|
| `packaging/arch/lapse-bin/PKGBUILD`, `packaging/arch/lapse-git/PKGBUILD` | AUR recipes |
| `packaging/debian/control` | .deb metadata |
| `packaging/rpm/lapse.spec` | .rpm recipe |
| `packaging/gentoo/ebuild.py` | writes the ebuild, with the crates from `Cargo.lock` |
| `packaging/appimage/AppRun` | AppImage start script |
| `io.github.canersin.Lapse.yml`, `flatpak/` | Flatpak manifest; `flatpak/cargo-sources.py` lists the crates |
| `flake.nix`, `nix/package.nix` | Nix flake |

## Reporting problems

Lapse can't be tested on every graphics card and distribution, so reports
help a lot, including "it works" ones.

- **In the window**: About > **Report a problem**, or Settings > Advanced > **Report a bug**. Lapse writes `lapse-report.txt`, opens the folder it is in, and opens a GitHub issue with your version, system, desktop, graphics card and install method filled in. Describe what happened and attach the file. **It works on my PC** opens a short compatibility report instead.
- **On the command line**: `lapse report` writes the same file and prints both links.

The report has your settings and the last 150 lines of `daemon.log`,
`recorder.log` and `gui.log`. Your home folder is replaced with `~`, your user
name with `<user>`, and Discord webhook links are removed. Read it before you
attach it if you want to be sure. You need a free GitHub account to open an
issue.

## License

Lapse is free software under the [GNU General Public License v3.0](LICENSE).
Its icons are Google's [Material Symbols](https://fonts.google.com/icons), under the [Apache License 2.0](assets/MATERIAL-SYMBOLS-LICENSE.txt).

Source code, releases and bug reports: <https://github.com/canersin/Lapse>
