# One quick question · Pigeon

A 63.5-second launch short at 1920 × 1080, 30 fps. There are minutes
until demo check-in and one route is still untested. Follow the question
from a team room to the teammate’s private review, then back to the room
as a clearly labeled reply. Then a quick look at what else is private
to you: the coding agents on your computer, your roadmap board and
usage, and the rules for how far your pigeon goes on its own.

The airmail cards, countdown, illustrated globe, carrier and terminal
are editable vector animation. The soundtrack is an original
procedural instrumental and foley, with no narration or stock tracks.

## Feature tour

`tour.py` is a second, 91.8-second cut in the same style: a tour of
what is in 0.9, one feature to a scene. It covers the agent watch
(live graph and list), alerts, pause, stop, message and peek, change
review, cost, pins and tags, the board, usage, the desktop window and
terminal, rooms, asking a teammate's pigeon, host-offline delivery and
your own relays, the team board, your rules and providers, and install
and update. `tour_score.py` is its original 120 BPM cue with foley timed
to the drawn actions, and `tour.vtt` holds its captions. Every screen in
it is drawn from the app's labels and states with fictional data, not
captured. It shows no field trial and no signed-in provider run.

`/usr/bin/python3 -B tour.py` writes a review sheet of two frames per
scene to `../tour-proof.jpg`; pass times in seconds to pick frames.
Scene lengths are in `LENGTHS`; the cut times, the score's cues and the
wipes follow from them, but captions need moving by hand.

## Rebuild

After installing these system dependencies, rendering does not need a
browser, credentials or network access. On Ubuntu or Debian:

```sh
sudo apt-get install -y python3 python3-cairo python3-numpy python3-pil ffmpeg fontconfig
/usr/bin/python3 -B launch-film/build.py out          # both films
/usr/bin/python3 -B launch-film/build.py out tour     # just the tour
ffprobe -v error -show_entries stream=codec_name,width,height,r_frame_rate,nb_frames,duration,channels -of json out/launch.mp4
```

Run from the repository root (or the directory containing
`launch-film` in a source archive). The builder writes `NAME.mp4`,
`NAME.jpg` and `NAME.vtt` for each film to the requested directory, replacing
those files if present. It streams every full-resolution frame (1,905 for the launch film, 2,754 for the tour)
directly into FFmpeg, muxes the stereo 48 kHz score and decodes both
tracks to check the result. Encoder versions can change output bytes.

From the repository root the Pages build,
`sh scripts/build-launch-site.sh`, also makes a 720p VP9/Opus fallback
for each film and runs the site’s artifact validation.

## Edit the cut

- **Story and timing:** `film.py` holds the scene cut times and shared
  duration. Update the relevant cues in `captions.vtt` if a cut moves.
  `/usr/bin/python3 -B film.py` writes a tiled visual review sheet to
  `../pigeon-film-proof.jpg`.
- **Art:** `drawing.py` holds the paper palette, type, stamps, carrier
  and globe. The carrier animation follows the bundled product mark.
- **Score:** `score.py` holds the seeded 120 BPM composition and timed
  transitions. It reads duration from `film.py`.
- **UI:** `assets/candidate-reply.png` is a tight crop of the repository's
  staged Chromium owner-workspace fixture (`chat-wide.png`). The crop
  shows the fictional room question and labeled pigeon answer, and
  excludes unrelated test content. The rest of the workflow is illustrated.
  The agent watch, board and rules scenes are drawn from the app's
  labels and states, not screen captures.

## What this cut shows

This is a product walkthrough using fictional data. The timer is not an
event record. The globe does not measure latency or prove public routing.
The green check belongs to the fictional team's staging project, not
Pigeon's CI. The edit is not evidence that a signed-in provider answered
across two independent networks; that field trial is pending. The agent
names, lane progress, finish range and usage figures are fictional. The
rules scene shows the settings, not an automatic reply being sent; the
film does not demonstrate trusted auto-replies.

## Sources

- App mark and staged workspace: moneytosms/pigeon.
- Land polygons: Natural Earth, 1:110m physical land, public domain.
  https://www.naturalearthdata.com/about/terms-of-use/
- DM Sans, Caveat and DM Mono: bundled with their SIL Open Font Licenses
  in `fonts/`. No external font or analytics requests.

Earlier uncropped capture tooling and its local synthetic-art assets are
retained for provenance. They are not needed for the new cut.
