# Changelog

## 0.5.0 — 29 December 2026

The first public version of Crepuscolo, based on RustCord 0.4.43.

> [!WARNING]
> **Discord can suspend accounts that use Crepuscolo. It has already happened** to an account used with it in
> December 2026. Don't use it with an account you can't afford to lose.

**New since RustCord 0.4.43**

- **Servers:** Discover, joining questions, Channels & Roles, Browse Channels, the Server Guide, server rules, and events
  you can create, edit, start and end
- **Chat:** the inbox with messages saved for later, voice messages, a draft for every channel, ending polls, publishing
  announcements, and starting and managing threads
- **Voice:** stage channels, screen sharing and camera on Linux, and "Play Sounds in My Voice", which sends soundboard
  sounds with your microphone so people who turned the soundboard down hear them too
- **Interface:** one accent colour taken from the theme, icon-only tools in the title bar and animations throughout
  (Settings → Accessibility turns them off)
- **Plugins:** 60 built in, up from 6
- **Linux:** a .deb package, an installer with a window, and start on login
- **Windows:** its own name, icon and folders, so it can be installed next to RustCord

**Good to know**

- Crepuscolo is unofficial, not made or endorsed by Discord, and third-party clients are against Discord's Terms of
  Service.
- It doesn't update itself. To update, install the newer version over the old one.
- The Windows version gets less everyday use than the Linux one. The installer isn't code-signed, so SmartScreen may warn
  you: More info → Run anyway.
- On its first start it downloads Discord's fonts from discord.com.

**Which file?** `.deb` for Debian, Ubuntu, Mint and Zorin; `.tar.gz` for any other Linux; `CrepuscoloSetup-…-linux-x86_64`
for an installer with a window on Linux; `CrepuscoloSetup-….exe` for Windows. Each has its `.sha256`.
