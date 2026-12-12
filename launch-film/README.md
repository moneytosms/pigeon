# One quick question · Pigeon 0.9

A 58.2-second launch short at 1920 × 1080, 30 fps. A release is minutes away.
Two developers need to answer one question. The carrier, stamps, rolling
globe, countdown and terminal are vector animation. The sound comes from
an original procedural score, not a narration or a stock loop.

## Rebuild the complete film

No browser, service, credentials, API key or network access is needed once
the following system dependencies are installed. This code uses the
**system** Python paired with distribution packages. On Ubuntu or Debian:

```sh
sudo apt-get update
sudo apt-get install -y python3 python3-cairo python3-numpy python3-pil ffmpeg fontconfig
cd launch-film
/usr/bin/python3 -B build.py out
ffprobe -v error -show_entries stream=codec_name,width,height,r_frame_rate,nb_frames,sample_rate,channels -of json out/launch.mp4
```

If you extracted the ZIP, run these commands from the folder containing
`launch-film`. From the root of Pigeon's repository, the Pages build can
instead use `/usr/bin/python3 -B launch-film/build.py site/assets`.
The destination is resolved relative to your current directory. It will
overwrite launch.mp4, launch.jpg and launch.vtt in that directory.
The builder streams 1,746 frames to FFmpeg, muxes the stereo 48 kHz score,
and checks both streams for decode errors. No cache of full-resolution
frames is needed. Allow a few minutes on a CPU.

Reference render: Debian 13, Python 3.13, Pycairo 1.27.0, Cairo 1.18.4,
NumPy 2.2.4, Pillow 11.1.0, FFmpeg 7.1.6 with libx264 and AAC. Fontconfig
loads the bundled fonts. Other library/encoder versions may differ slightly
in antialiasing, font hinting and bytes; compare visually rather than by hash.

## Make a change

- **Story and timing**: edit `CUTS` and scene functions in `film.py`.
  Times are seconds relative to each scene. The opening clock is fictional.
  Adjust the transition in the outgoing shot and the cue times in
  `captions.vtt` if you move a cut. `/usr/bin/python3 -B film.py` writes
  a quick visual review sheet to `../proof.jpg`.
- **Art**: `drawing.py` contains colors, typography, stamps, the custom
  articulated carrier and orthographic projection. The pigeon was redrawn
  from the bundled product icon. All paths, labels and nodes are editable.
- **Sound**: `score.py` defines the 120 BPM harmonic sequence, variable
  picking patterns, stereo effects and percussion. Its seeded noise makes
  repeat renders consistent. If extending the film, adjust T in score.py
  and DURATION in film.py together.
- **Screens**: the four PNGs are cropped, real Chromium captures from
  Pigeon's browser relay preview. The pin inputs are masked; there is no
  real invitation, account, personal data or credential in these assets.
  The fictional dialogue was exchanged by two local browser contexts. A
  short guest display ID is synthetic, not an authentication pin. The
  editing animates the disclosure of those rows and adds editorial
  annotations, not live performance timing. Illustrated routes and the
  stylized native terminal are not a WAN or cross-platform field test.
  No provider or agent is claimed to have handled the messages.

## Optional: replace the screen captures

The rebuild above does **not** need this step. Use a temporary local
checkout of moneytosms/pigeon with the relay app and the paired-chat
layout fix, and copy this source to `launch-film/` at its root. The
reference uses build/foundation 5c9becb plus the paired.css fix in the
v0.9 wave. Use Node 24, pnpm 11.25.0, and Chromium. Close anything using
local ports 4427–4428. From the repository root, in a POSIX shell:

```sh
pnpm install --frozen-lockfile --ignore-scripts
VITE_PIGEON_RELAY_ORIGIN=http://127.0.0.1:4428 pnpm build:relay
CHROMIUM=/path/to/chromium node launch-film/recapture.mjs
/usr/bin/python3 -B launch-film/crop.py
```

The capture harness runs a temporary loopback-only static app and a
separate local relay, verifies delivery in both directions, and ends the
room. Use only fictional content. Inspect each PNG before sharing; the
CSS, viewports and crop coordinates must agree. Only run crop.py once on
fresh root-size captures. The checked-in crops already have this applied.

## Sources

- Pigeon icon and app UI: moneytosms/pigeon. The editable original
  `assets/pigeon.svg` is included for reference.
- Land polygons: Natural Earth, 1:110m physical land, public domain.
  https://www.naturalearthdata.com/about/terms-of-use/
  https://github.com/nvkelso/natural-earth-vector/blob/master/geojson/ne_110m_land.geojson
- DM Sans, Caveat and DM Mono: bundled with their SIL Open Font Licenses
  in `fonts/`. No external font or analytics requests.

## What the film establishes

The terminal scene is an illustration, not native screen capture. It shows
a Linux/macOS pair. A native receipt means the peer accepted a message
into its temporary store. For mixed-platform peers that store may be
in memory. It is not evidence of an on-disk backup or a human reading it.
The browser clip instead says “Sent to relay”; it does not promise a peer
receipt. The globe is a visual metaphor, not measured internet delivery.

The reference MP4 was checked with ffprobe and decoded in full: H.264,
1920 × 1080, 1,746 frames at 30 fps, 58.200 s; stereo AAC at 48,000 Hz,
58.200 s. FFmpeg's EBU R128 measurement was −16.7 LUFS integrated and
−1.5 dBFS true peak. Rebuilds need not match byte for byte.
