<div align="center">

<img src="apps/rustcord/assets/icon-256.png" width="112" alt="Crepuscolo's logo">

# Crepuscolo

**A native Discord client for Linux and Windows, written in Rust.**<br>
No Electron and no browser engine: one small program that looks and works like Discord.

[![Release](https://img.shields.io/github/v/release/crepuscolohh/crepuscolo?label=release&color=5865F2)](https://github.com/crepuscolohh/crepuscolo/releases/latest)
[![Linux build](https://github.com/crepuscolohh/crepuscolo/actions/workflows/linux.yml/badge.svg?branch=main)](https://github.com/crepuscolohh/crepuscolo/actions/workflows/linux.yml)
[![Windows build](https://github.com/crepuscolohh/crepuscolo/actions/workflows/windows.yml/badge.svg?branch=main)](https://github.com/crepuscolohh/crepuscolo/actions/workflows/windows.yml)
[![License](https://img.shields.io/badge/license-PolyForm%20Noncommercial-ed4245)](LICENSE)

[Website](https://crepuscolohh.github.io/crepuscolo/) · [Install](#install) · [Features](#features) · [Plugins and themes](#plugins-and-themes) · [Privacy](#privacy-and-security) · [Build](#build-from-source) · [FAQ](#faq) · [Changelog](CHANGELOG.md)

<img src="docs/screenshots/chat.png" width="900" alt="Crepuscolo showing a server's chat, channel list and member list">

</div>

> [!IMPORTANT]
> **This version is discontinued.** It gets no more updates or fixes. The one still developed is
> [Crepuscolo Desktop](https://github.com/crepuscolohh/project-crepuscolo).

> [!WARNING]
> **Discord can suspend accounts that use Crepuscolo. It has already happened:** in December 2026 an
> account used with it was suspended for suspicious activity. It was later restored, but Discord still
> refuses its logins from Crepuscolo. A second account then had the same problem after logging in. We
> don't know exactly what triggered it.
>
> Crepuscolo is unofficial, not made or endorsed by Discord, and third-party clients are against Discord's
> Terms of Service. Don't use it with an account you can't afford to lose.

Crepuscolo is a modified version of [RustCord](https://github.com/VRonGitHub/RustCord) 0.4.43. It adds the
parts of Discord that were missing, a calmer animated interface, more plugins and much better Linux support.
RustCord's author has nothing to do with it: please report Crepuscolo's problems [here](https://github.com/crepuscolohh/crepuscolo/issues).

## Install

Everything is on the [releases page](https://github.com/crepuscolohh/crepuscolo/releases/latest). Each file has
a `.sha256` next to it, to check your download.

| Your system | Download |
| --- | --- |
| Debian, Ubuntu, Mint, Zorin | `crepuscolo_<version>_amd64.deb` |
| Any other Linux | `crepuscolo-<version>-linux-x86_64.tar.gz` |
| Linux, with an installer window | `CrepuscoloSetup-<version>-linux-x86_64` |
| Windows 10 (1903 or newer) and 11 | `CrepuscoloSetup-<version>.exe` |

All of them are for 64-bit Intel and AMD PCs. Crepuscolo doesn't update itself: to update, install the newer
version over the old one. Your settings and login stay.

### Linux

**The .deb package:**

```sh
sudo apt install ./crepuscolo_*_amd64.deb
```

**The .tar.gz**, for your account only, without root. `./install.sh --uninstall` removes it again:

```sh
tar xf crepuscolo-*-linux-x86_64.tar.gz
cd crepuscolo-*-linux-x86_64
./install.sh
```

**The installer** asks where to install and whether to add a desktop shortcut:

```sh
chmod +x CrepuscoloSetup-*-linux-x86_64
./CrepuscoloSetup-*-linux-x86_64
```

You need a distribution from 2022 or newer (Ubuntu 22.04+, Debian 12+, Fedora 36+, Arch…) with WebKitGTK 4.1 for
the login page. The .deb installs it by itself; otherwise it's `webkit2gtk4.1` on Fedora and `webkit2gtk-4.1` on
Arch. Videos and screen sharing use GStreamer. On Wayland, Crepuscolo runs through XWayland and shares the screen
through your desktop's portal. On GNOME, the notification-area icon needs the AppIndicator extension.

### Windows

Run `CrepuscoloSetup-<version>.exe`. It installs for your account only, without administrator rights. The installer
isn't code-signed, so SmartScreen may warn you: **More info → Run anyway**.

Crepuscolo is made and used on Linux. The Windows version is built and tested automatically on every change, but it
gets far less everyday use, so please [report what doesn't work](https://github.com/crepuscolohh/crepuscolo/issues).

For scripts, `CrepuscoloSetup-<version>.exe /S [--dir <folder>] [--no-desktop] [--no-launch]` installs silently, and
`crepuscolo-uninstall.exe /S [--delete-data]` removes it. The Linux installer takes `--silent` with the same options.

### Try it without an account

`crepuscolo --demo` starts with made-up servers and people and doesn't log in to Discord. The screenshots here come
from it.

## Features

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/themes.png" alt="The same chat in four colour themes"><br><sub>Discord's themes, with every Nitro gradient</sub></td>
    <td width="50%"><img src="docs/screenshots/events.png" alt="A server's events"><br><sub>Server events: create, start and end them</sub></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/emoji-picker.png" alt="The emoji picker"><br><sub>Emoji, GIF and sticker pickers</sub></td>
    <td><img src="docs/screenshots/plugins.png" alt="The plugins page in the settings"><br><sub>60 plugins, each with its own settings</sub></td>
  </tr>
</table>

**Interface**

- Discord's layout, icons, colours and menus, drawn natively: one process, no web page
- One frame around one page, with the accent colour (your theme's) only on where you are, the main button and unread
  counts
- One **Tools** button for everything Crepuscolo adds; star a tool to keep it in the title bar
- Short animations that answer what you do. Settings → Accessibility turns them off
- Dark, Ash and Onyx themes, your account's Nitro theme and every Nitro gradient

**Chat**

- Replies, edits, reactions and Super Reactions, polls, pins, forwarded messages, spoilers, embeds, stickers, code
  blocks in colour
- Emoji, GIF and sticker pickers, slash commands, spell checking with your system's dictionaries
- Voice messages, recorded and played; images, videos and audio in the chat; uploads by button, drag and drop or paste
- A draft for every channel, the inbox (unread, mentions, saved for later), search, quick switcher
- Threads and forum channels: start, close, lock, join and find closed ones

**Servers and friends**

- Folders, categories, permissions, invites, notification levels, unread state kept in step with your other devices
- Joining a server: its questions, Channels & Roles, Browse Channels, the Server Guide and its rules
- Discover, to browse and join public servers
- Events: see, create, edit, start and end them, repeating ones too
- Friends, DMs and group DMs, profiles, statuses, Rich Presence and Spotify

**Voice and video**

- Calls and voice channels with noise suppression, echo cancellation, a volume for each person and end-to-end
  encryption (Discord's DAVE)
- Stage channels: raise your hand, invite speakers, start and end the stage
- Camera, and Go Live screen sharing up to source quality at 60 fps; watch up to four streams at once
- The soundboard, with "Play Sounds in My Voice": your sounds go out with your microphone, so people who turned the
  soundboard down hear them too

Not there yet: Activities.

## Plugins and themes

Rencord is the built-in mod system. Vencord's plugins change Discord's web page, which Crepuscolo doesn't have, so they
can't run here; 60 plugins, many of them popular Vencord ones, are built in natively instead. You'll find them in
**Settings → Crepuscolo Plugins**. A few of them:

| Plugin | What it does |
| --- | --- |
| MessageLogger | Keeps deleted messages and shows what edited ones said before |
| ClearURLs | Removes tracking parameters from the links you send |
| SilentTyping | Others don't see that you're typing |
| ShowHiddenChannels | Lists the channels you can't open, with their topic and roles |
| CallTimer, VoiceLogs | How long you've been in a call, and who joined and left |
| Quick Snippets | Saved replies that expand when you type `;name` |
| Chat Exporter | Saves a chat as Markdown, HTML or JSON |
| Custom Rich Presence Studio | An activity of your own on your profile |
| Focus / Zen Mode | Hides everything except the chat |

Some plugins, such as FakeDeafen, do things Discord's own client never does, which makes an account easier to notice.
They stay off until you turn them on.

**Themes:** Settings → Themes takes the address of a Vencord or BetterDiscord theme or a `.css` file, plus your own
QuickCSS. Colours carry over; layout rules, fonts and background images don't.

<details>
<summary><b>Writing a plugin</b></summary>

Implement `rencord::Plugin` in `crates/rencord/src/plugins/` and add it to `plugins::builtin()`. Every hook does
nothing unless you write it:

```rust
pub struct NoReplyMention;

impl Plugin for NoReplyMention {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "NoReplyMention",
            name: "NoReplyMention",
            description: "Don't ping people when replying.",
            authors: &["you"],
            vencord_equivalent: Some("NoReplyMention"),
            default_enabled: false,
        }
    }

    fn before_send(&mut self, _cx: &Cx, msg: &mut OutgoingMessage) -> bool {
        if msg.message_reference.is_some() {
            msg.allowed_mentions = Some(AllowedMentions {
                parse: vec!["users".into(), "roles".into(), "everyone".into()],
                replied_user: false,
            });
        }
        true // false would cancel the message
    }
}
```

The hooks are `before_send`, `before_edit`, `message_create`, `message_update`, `message_delete`, `typing`,
`message_actions` with `run_message_action` (the message menu), `start` and `stop`. Declare settings with
`SettingDef::{bool, text, select}` and Crepuscolo draws them. A plugin that crashes is turned off instead of taking
the program down.

</details>

## Privacy and security

- **You log in on Discord's own page**, shown in an embedded browser (WebKitGTK on Linux, WebView2 on Windows) that
  closes as soon as you're in. Crepuscolo keeps the session token in your desktop's keyring or in Windows Credential
  Manager and sends it only to Discord. Before that page opens, it tells you what can happen to your account.
- **Discord's device cookies stay on your PC**, in `device.json` in the settings folder: with them Discord recognises
  the same PC at the next start or login. They can't log anyone in, and they're sent only to Discord.
- **No telemetry.** Crepuscolo has no server of its own and doesn't call Discord's tracking endpoints.
- **It presents itself to Discord as Discord's web client** and paces its requests like it, because clients that stand
  out risk being flagged by the anti-spam.
- **What stays on your PC:** settings in `~/.config/crepuscolo`; pictures, fonts, a snapshot of your account and recent
  messages in `~/.cache/crepuscolo`, in folders only your user can open but not encrypted. On Windows they're in the
  `Crepuscolo` folders of `%APPDATA%` and `%LOCALAPPDATA%`, and the snapshot and messages are encrypted for your Windows
  account. Logging out deletes the snapshot and messages.

<details>
<summary><b>Everything Crepuscolo connects to</b></summary>

- discord.com and Discord's other addresses. On its first start it also downloads Discord's fonts from there: they
  can't be shared with the program, so until then text is drawn in Hanken Grotesk
- jsDelivr, for the emoji pictures (Twemoji)
- the sites of images, link previews and players in messages (YouTube, Spotify, Twitch, Tenor…), as Discord's client
  does, and hCaptcha when Discord asks for a captcha
- Spotify, if you connected it to your Discord account, for its controller and Listen Along
- the address of a theme you add, and the image-search or translation site you choose in a message's menu

</details>

## Build from source

You need [Rust](https://rustup.rs) 1.88 or newer and [Git](https://git-scm.com).

```sh
git clone https://github.com/crepuscolohh/crepuscolo.git
cd crepuscolo
cargo run --release -- --demo   # made-up servers, no account needed
cargo run --release             # with your account
```

**On Linux**, first install the development libraries. For Debian and Ubuntu:

```sh
sudo apt install build-essential pkg-config cmake nasm libwebkit2gtk-4.1-dev libgtk-3-dev \
  libasound2-dev libdbus-1-dev libssl-dev libxdo-dev
```

`./build-linux-installer.sh` then makes the .deb, the .tar.gz and the installer in `dist/`.

**On Windows**, install the [Visual Studio C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
with "Desktop development with C++" and, for faster video, NASM (`winget install NASM.NASM`). `build-installer.cmd`
then makes `dist\CrepuscoloSetup-<version>.exe`.

`cargo test --workspace` runs the tests. The files on the releases page are made by the
[workflows](.github/workflows) of this repository, from the tagged code.

| Folder | What's in it |
| --- | --- |
| `apps/rustcord` | The program: interface (egui), account, background network thread, demo |
| `apps/setup` | The installers and uninstallers |
| `crates/discord` | Discord's data, its REST API and gateway |
| `crates/voice` | Calls, camera and Go Live, with end-to-end encryption |
| `crates/rencord` | Plugins and the theme translator |
| `crates/vendor` | egui's renderer and text engine, patched so text looks as it does in Chrome |
| `docs` | The website (GitHub Pages serves this folder) and the screenshots |
| `packaging` | The Linux packages, and RustCord's macOS packaging (not used or tested here) |
| `server` | RustCord's optional badge registry; Crepuscolo's builds don't use it |

## FAQ

**Can I get banned for using it?** Any third-party client is against Discord's Terms of Service, and it has
already happened more than once: see the warning at the top of this page.
Crepuscolo behaves as much like Discord's web client as it can, but nobody can promise you anything.

**Is there a macOS version?** No. RustCord has one.

**Why are the folders called `rustcord`?** They keep RustCord's names, so its changes are easier to bring over.

## Contributing

Bug reports and ideas are welcome: open an [issue](https://github.com/crepuscolohh/crepuscolo/issues). Before a pull
request, please run `cargo test --workspace`. Contributions are released under the project's licence.

Found a security problem? [Report it privately](https://github.com/crepuscolohh/crepuscolo/security/advisories/new)
instead of opening an issue (see [SECURITY.md](SECURITY.md)).

## License

Crepuscolo is under the [PolyForm Noncommercial License 1.0.0](LICENSE), like RustCord. You can use, change and share it
for free for anything noncommercial, and you can't sell it or make money with it. Every copy must keep this line:

> Required Notice: Copyright (c) 2026 VRonGitHub (https://github.com/VRonGitHub/RustCord)

`crates/voice` is adapted from an MIT-licensed project and stays under MIT OR Apache-2.0 (see its
[NOTICE](crates/voice/NOTICE.md)). Third-party code and assets keep their own licences: see
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). Discord's name, logo, artwork and fonts belong to Discord Inc. and its
licensors and aren't covered by this licence.
