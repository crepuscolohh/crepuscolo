# Changelog

## 0.6.1 — 29 December 2026

Crepuscolo keeps what Discord gives it, waits when Discord says so, and stops repeating itself.

> [!WARNING]
> **Discord can suspend accounts that use Crepuscolo, and a second account has now had the same problem.** These are
> real mistakes, now fixed, but we don't know if they had anything to do with it. They were tested with automated tests
> and in the demo, not with a real account. Don't use Crepuscolo with an account you can't afford to lose.

**Fixed: what Discord sees**

- The cookies by which Discord recognises your PC were thrown away after every login and every start, so you looked like
  a new device each time. They're kept now, and the login page and the app share them
- When Discord asked to wait more than a minute, Crepuscolo tried again after 60 seconds. Now it sends nothing until the
  time is up, and tells you how long that is
- Requests without content left out the line that says so
- With a broken Spotify connection, Crepuscolo asked Discord for a new Spotify token every few seconds, without end.
  Now it waits 10 minutes, or until you reconnect Spotify
- Opening the server tag list asked about all your servers at once. Now it asks about the ones you can see, one at a time

**Fixed: Linux**

- Opening the login page could close Crepuscolo when it was started without `WAYLAND_DISPLAY` in a Wayland session

**Good to know**

- If Discord has already refused your account's logins from Crepuscolo, don't keep trying here: use discord.com or
  Discord's own app
- The device cookies are kept in `device.json` in Crepuscolo's settings folder. They can't log anyone in
- On Windows this version is built and tested automatically, but nobody has tried its login page by hand
- To update, install this version over the old one. Your settings and login stay

**Which file?** `.deb` for Debian, Ubuntu, Mint and Zorin; `.tar.gz` for any other Linux; `CrepuscoloSetup-…-linux-x86_64`
for an installer with a window on Linux; `CrepuscoloSetup-….exe` for Windows. Each has its `.sha256`.

## 0.6.0 — 29 December 2026

A new look: one frame, one page, and red only where it means something.

**The look**

- The title bar, servers, channels and your panel are one continuous frame, and what you're reading is a single rounded
  page inside it. Settings, server settings and the login follow the same shape
- Red marks where you are, the main button and unread counts. Tags and badges are neutral, and buttons that delete
  something no longer look like the main one
- No more hairlines between everything: space separates things. Cards, menus, fields and rows share the same corners
- Labels are written like normal text instead of in capitals

**Fewer buttons**

- **Tools**, one button at the top right, replaces the row of 17 icons. Everything is in there by name; star a tool to
  keep it in the bar. A switch that's on shows in the bar until you turn it off. Tools you had chosen to show or hide
  in the old bar start unpinned
- The message box has the + menu, the microphone and one smiley, which opens emoji, GIFs and stickers. Gifts and apps are
  in the + menu. The new ComposerButtons plugin (it replaces CleanComposer) puts the old buttons back

**Fixed**

- The labels of apps' grey buttons were invisible in the light theme
- "Send Friend Request" didn't fit its button
- "… is typing" was drawn over the messages when you had scrolled up

**Good to know**

- **Discord can suspend accounts that use Crepuscolo.** That hasn't changed: don't use it with an account you can't
  afford to lose
- The new look was checked in the demo, not with a real account or during a live call
- To update, install this version over the old one. Your settings and login stay

**Which file?** `.deb` for Debian, Ubuntu, Mint and Zorin; `.tar.gz` for any other Linux; `CrepuscoloSetup-…-linux-x86_64`
for an installer with a window on Linux; `CrepuscoloSetup-….exe` for Windows. Each has its `.sha256`.

## 0.5.1 — 29 December 2026

A warning before you log in, and fewer requests to Discord.

> [!WARNING]
> **Discord can suspend accounts that use Crepuscolo**, and nothing in this version guarantees that it won't. The
> changes were tested in the demo and with automated tests, not with a real account. Don't use it with an account you
> can't afford to lose.

**Before you log in**

- A warning about account suspensions, and what to do if it happens to yours, before Discord's login page opens. You can
  switch it off
- When Discord ends your session, Crepuscolo says so, and what to do next, instead of going straight back to the login page

**Fewer requests to Discord**

- Nothing is sent before the session is connected, and nothing more once Discord has refused the login
- Trending GIFs, your own profile and your older settings load when you open them, not at every start
- A profile loads when you press a name, not when the pointer passes over it
- Opening a channel loads its latest messages only. Older ones load as you scroll up
- Reading a channel marks it read once every few seconds, not at every message
- Blocking someone and friend requests by username take turns with your other friend-list changes
- Quick changes of status, or of mute and deafen, are sent once, with where you ended up
- "@" searches wait until you pause typing

**Good to know**

- If you had scrolled far up in a channel, it may open at its latest messages next time.
- To update, install this version over the old one. Your settings and login stay.

**Which file?** `.deb` for Debian, Ubuntu, Mint and Zorin; `.tar.gz` for any other Linux; `CrepuscoloSetup-…-linux-x86_64`
for an installer with a window on Linux; `CrepuscoloSetup-….exe` for Windows. Each has its `.sha256`.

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
