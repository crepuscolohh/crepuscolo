# Third-party notices

## RustCord

Crepuscolo is a modified version of [RustCord](https://github.com/VRonGitHub/RustCord) 0.4.43,
used and shared under the PolyForm Noncommercial License 1.0.0 ([LICENSE](LICENSE)):

> Required Notice: Copyright (c) 2026 VRonGitHub (https://github.com/VRonGitHub/RustCord)

The built-in font and the code that downloads Discord's own fonts come from RustCord 0.4.62, under
the same licence. RustCord's author has nothing to do with Crepuscolo and doesn't support it.
The notices below are RustCord's; where they say "RustCord", the same holds for Crepuscolo.

## Serein

Parts of RustCord are adapted from [Serein](https://github.com/ViceVerse-cz/Serein)
(commit a0e72cc), used under its MIT license (Serein is MIT OR Apache-2.0):

| RustCord file | Adapted from |
| --- | --- |
| `crates/discord/src/fingerprint.rs` | `crates/client-core/src/fingerprint.rs` |
| `crates/discord/src/settings_proto.rs` | `crates/discord-protocol/src/guild_folders.rs`, `activity_sharing.rs` |
| `apps/rustcord/src/login_view.rs` | `crates/platform/src/lib.rs` (`LoginView`) |
| `apps/rustcord/src/login-handoff.js` | `crates/platform/src/login-handoff.js` |
| `crates/voice/` (voice calls, Go Live) | `crates/discord-voice/`, `crates/client-core/src/screen.rs`, `crates/platform/src/audio.rs`, `apps/desktop/src/voice.rs`; file-by-file list, changes and the licences of its dependencies (davey, openmls, hpke-rs under MPL-2.0, libopus, cpal, OpenH264, windows-capture…) in [`crates/voice/NOTICE.md`](crates/voice/NOTICE.md) |

Design measurements for the profile card, upload tiles and dividers also follow Serein's UI.

```
MIT License

Copyright (c) 2026 Serein contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

Emoji images are [Twemoji](https://github.com/jdecked/twemoji) (CC-BY 4.0), loaded from jsDelivr.

## emojibase

`apps/rustcord/src/emoji_data.rs` (the emoji picker's list: Unicode's emoji in
order, by category, with the JoyPixels shortcode names Discord uses) is
generated from [emojibase-data](https://github.com/milesj/emojibase) 17.0.0
(MIT, Copyright (c) 2017-2019 Miles Johnson).

## emoji-data

`apps/rustcord/src/shortcodes.rs` (emoji shortcode names) is generated from
[iamcal/emoji-data](https://github.com/iamcal/emoji-data):

```
The MIT License (MIT)

Copyright (c) 2013 Cal Henderson

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## nnnoiseless (RNNoise)

Voice & Video's "Voice Isolation" (noise suppression in `crates/voice/src/settings.rs`)
uses [nnnoiseless](https://github.com/jneem/nnnoiseless) 0.5.2, a Rust port of Xiph's
[RNNoise](https://gitlab.xiph.org/xiph/rnnoise), including its trained model:

```
Copyright (c) 2020, Joe Neeman
Copyright (c) 2017, Mozilla
Copyright (c) 2007-2017, Jean-Marc Valin
Copyright (c) 2005-2017, Xiph.Org Foundation
Copyright (c) 2003-2004, Mark Borgerding

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:

- Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.

- Redistributions in binary form must reproduce the above copyright
notice, this list of conditions and the following disclaimer in the
documentation and/or other materials provided with the distribution.

- Neither the name of the Xiph.Org Foundation nor the names of its
contributors may be used to endorse or promote products derived from
this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
``AS IS'' AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED.  IN NO EVENT SHALL THE FOUNDATION
OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

Its FFT dependencies (easyfft, rustfft, realfft and their helpers) are MIT OR Apache-2.0
or MIT; see [`crates/voice/NOTICE.md`](crates/voice/NOTICE.md).

## sonora (WebRTC echo cancellation)

Voice & Video's "Echo Cancellation" (`crates/voice/src/echo.rs`) is WebRTC's AEC3, through
[sonora](https://github.com/dignifiedquire/sonora) 0.3.0, a pure-Rust port of WebRTC's audio
processing module (the crates sonora, sonora-aec3, sonora-agc2, sonora-ns,
sonora-common-audio, sonora-fft and sonora-simd):

```
Copyright (c) 2011, The WebRTC Project Authors. All rights reserved.
Copyright (c) 2016, Arun Raghavan and contributors. All rights reserved.
Copyright (c) 2026, dignifiedquire. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

  * Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.

  * Redistributions in binary form must reproduce the above copyright
    notice, this list of conditions and the following disclaimer in
    the documentation and/or other materials provided with the
    distribution.

  * Neither the name of Google nor the names of its contributors may
    be used to endorse or promote products derived from this software
    without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

Its other dependencies are listed in [`crates/voice/NOTICE.md`](crates/voice/NOTICE.md).

## OpenH264

Go Live (screen sharing, `crates/voice`) decodes watched streams, and encodes when no
hardware encoder is available, with Cisco's [OpenH264](https://github.com/cisco/openh264),
compiled from source by the [openh264](https://github.com/ralfbiedert/openh264-rs) 0.9.8
crate (BSD-2-Clause, Ralf Biedert):

```
Copyright (c) 2013, Cisco Systems
All rights reserved.

Redistribution and use in source and binary forms, with or without modification,
are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this
  list of conditions and the following disclaimer.

* Redistributions in binary form must reproduce the above copyright notice, this
  list of conditions and the following disclaimer in the documentation and/or
  other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
(INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON
ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

The copyright licence does not cover H.264 patents. Cisco pays the MPEG LA royalties only
for its own prebuilt OpenH264 binaries; a build from source, as here, carries no such
licence. Screen capture uses [windows-capture](https://github.com/NiiightmareXD/windows-capture)
2.0.1 (MIT); the hardware encoder is Windows' own Media Foundation.

## Simple Icons

The platform logos directly in `apps/rustcord/assets/connections/` (the `.svg` files shown
beside profile connections and in "Member Since") are from [Simple Icons](https://simpleicons.org)
13.21.0, released under [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/).
(Its `add/` and `tile/` folders are covered under "Discord's artwork and fonts" below.)
The logos themselves remain trademarks of their owners; RustCord only uses them
to say which service an account is on, as Discord does.

## egui_glow and epaint

`crates/vendor/egui_glow` and `crates/vendor/epaint` are
[egui_glow and epaint](https://github.com/emilk/egui) 0.29.1 (MIT OR Apache-2.0, Copyright (c)
2018-2021 Emil Ernerfeldt; their licence texts are in both folders), changed so text looks as
it does in Chrome:

- egui_glow (`src/painter.rs`, `src/shader/fragment.glsl`): the font atlas's coverage gamma
  (0.45 in the atlas, 0.40 applied in the shader), LCD subpixel text through dual-source
  blending (GLSL 3.30), and a mipmap bias for downscaled images.
- epaint (`src/text`, `src/emoji.rs`, `src/text/hinted.rs`): font sizes and glyph advances are
  not rounded to whole pixels, GPOS kerning, TrueType hinting (through skrifa), colour
  emoji glyphs, shaping for Arabic and other joining scripts (through rustybuzz) and
  right-to-left text (through unicode-bidi); it gained the skrifa, ttf-parser, rustybuzz and
  unicode-bidi dependencies for this. rustybuzz (a Rust port of HarfBuzz) and unicode-bidi are
  MIT licensed (unicode-bidi: MIT OR Apache-2.0) and come from crates.io.

## Discord's artwork and fonts

RustCord reproduces Discord's interface, and these files are Discord's (or its licensors')
own work. They are **not** covered by RustCord's licence and no licence to them
is granted here:

- `apps/rustcord/fonts/discord-icons.ttf` and `fonts/discord-icons-src/discord_icons.json`:
  Discord's interface icons (SVG paths read from its web client).
- `apps/rustcord/assets/add-server/`, `assets/boosts/`, `assets/server-tag/`, and
  `assets/connections/add/` and `tile/`: Discord's artwork and its platform icons (the logos
  are trademarks of their owners).

RustCord's own logo (`apps/rustcord/assets/rustcord.svg`) is under RustCord's licence. Emoji images and Discord's notification sounds are not in the repository: they are
loaded from jsDelivr and discord.com when needed. Neither are the fonts gg sans (Discord),
Ginto Nord (Dinamo) and Pricedown (Typodermic): Crepuscolo downloads the files Discord's web
client uses from discord.com when it first starts, and keeps them on the user's PC
(`apps/rustcord/src/discord_fonts.rs`, which unpacks them with
[wuff](https://github.com/nicoburns/wuff), MIT).

## Fonts under the SIL Open Font License

`apps/rustcord/fonts/hanken-grotesk/` is RustCord's built-in font: Hanken Grotesk 3.013,
Copyright 2021 The Hanken Grotesk Project Authors (https://github.com/marcologous/hanken-grotesk),
scaled and spaced for RustCord by the `build.py` beside it.

The website in `docs/` uses copies of two of these fonts: Hanken Grotesk, and MuseoModerno (`dns6-Modern.otf` below).

`apps/rustcord/fonts/dns/` holds the display-name fonts, renamed builds made for Discord:

| File | Copyright |
| --- | --- |
| `dns3-Sakura.ttf` | Copyright 2019 The Cherry Bomb Project Authors (https://github.com/satsuyako/CherryBomb) Portions Copyright 2025 Discord Inc. |
| `dns4-Jellybean.ttf` | Copyright (c) 2007 Angel Koziupa (sudtipos@sudtipos.com), Copyright (c) 2007 Alejandro Paul (sudtipos@sudtipos.com), with Reserved Font Name "Chicle" Portions Copyright 2025 Discord Inc. |
| `dns6-Modern.otf` | Copyright 2020 The MuseoModerno Project Authors (https://github.com/Omnibus-Type/MuseoModerno) Portions Copyright 2025 Discord Inc. |
| `dns7-Medieval.otf` | Copyright 2023 Max Lillo Portions Copyright 2025 Discord Inc. |
| `dns8-8Bit.ttf` | Copyright 2021 The Pixelify Sans Project Authors (https://github.com/eifetx/Pixelify-Sans) Portions Copyright 2025 Discord Inc. |
| `dns10-Vampyre.ttf` | © 2023, Jules Durand & Collletttivo Portions Copyright 2025 Discord Inc. |
| `dns12-Tempo.ttf` | Copyright 2017, The Mozilla Foundation Portions Copyright 2025 Discord Inc. |
| `dns13-MonkeyBars.ttf` | Copyright 2023 The Playpen Sans Project Authors (https://github.com/TypeTogether/Playpen-Sans) Portions Copyright 2025 Discord Inc. |
| `dns14-Mainframe.ttf` | Copyright 2018 The Orbitron Project Authors (https://github.com/theleagueof/orbitron), with Reserved Font Name: "Orbitron". Portions Copyright 2025 Discord Inc. |
| `dns15-Headbang.ttf` | Copyright (c) 2012, Pablo Impallari (www.impallari.com/impallari@gmail.com), Copyright (c) 2012, Brenda Gallo (gbrenda1987@gmail.com), Copyright (c) 2012, Rodrigo Fuenzalida (www.rfuenzalida.com/hello@rfuenzalida.com), with Reserved Font Name 'New Rocker' Portions Copyright 2025 Discord Inc. |
| `dns16-Journal.ttf` | Copyright (c) 2014 Indian Type Foundry (info@indiantypefoundry.com) Portions Copyright 2025 Discord Inc. |

All of them are under this licence:

```
-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded, 
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION & CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.
```
