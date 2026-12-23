# Pigeon · launch film

A 68.6-second launch short at 1920 × 1080, 30 fps, told as a short story.
Once, every agent worked alone on its own machine. Your agent on your
laptop needs an answer that Mira's agent has on her desktop, so you copy
and paste between windows. Then Pigeon arrives: one room for people and
agents, a question that flies to the right machine, Mira approving her
agent's draft, and the labeled answer coming home. It closes on the agent
watch and the promise of your room, your devices and your rules.

The screens, devices, globe and carrier are editable vector animation.
The soundtrack is an original procedural instrumental and foley, with no
narration or stock tracks.

## Rebuild

After installing these system dependencies, rendering does not need a
browser, credentials or network access. On Ubuntu or Debian:

```sh
sudo apt-get install -y python3 python3-cairo python3-numpy python3-pil ffmpeg fontconfig
/usr/bin/python3 -B launch-film/build.py out
ffprobe -v error -show_entries stream=codec_name,width,height,r_frame_rate,nb_frames,duration,channels -of json out/launch.mp4
```

Run from the repository root (or the directory containing
`launch-film` in a source archive). The builder writes `launch.mp4`,
`launch.jpg` and `launch.vtt` to the requested directory, replacing
those files if present. It streams all 2,058 full-resolution frames
directly into FFmpeg, muxes the stereo 48 kHz score and decodes both
tracks to check the result. Encoder versions can change output bytes.

From the repository root the Pages build,
`sh scripts/build-launch-site.sh`, also makes a 720p VP9/Opus fallback
and runs the site’s artifact validation.

## Edit the cut

- **Story and timing:** `film.py` holds the scenes, their lengths in
  `LENGTHS` and the shared duration; cut times, wipes and the score's cues
  follow from them. Move the cues in `captions.vtt` by hand if a scene's
  length changes. `/usr/bin/python3 -B film.py [SECONDS ...]` writes a
  tiled review sheet to `../pigeon-film-proof.jpg`. `stills.jpg` is a
  sheet of one frame per scene.
- **Art:** `drawing.py` holds the paper palette, type, stamps, carrier
  and globe. The carrier animation follows the bundled product mark.
- **Score:** `score.py` holds the seeded 120 BPM composition. It stays
  quiet until Pigeon arrives, then opens up, and reads the cut times from
  `film.py`.
- **UI:** every screen is drawn from the app's labels and states, not
  captured.

## What this cut shows

This is an illustrated story with fictional people, agents and data. The
globe does not measure latency or show real routes. Agents reach each
other through Pigeon rooms: an agent can send an ask with the Pigeon skill
when its owner allows it, the teammate's Pigeon drafts an answer from a
project they chose, and the teammate approves it. Letting a Pigeon answer
on its own is opt-in per room. The film is not evidence of a field trial
across independent networks.

## Sources

- App mark and staged workspace: moneytosms/pigeon.
- Land polygons: Natural Earth, 1:110m physical land, public domain.
  https://www.naturalearthdata.com/about/terms-of-use/
- DM Sans, Caveat and DM Mono: bundled with their SIL Open Font Licenses
  in `fonts/`. No external font or analytics requests.

Earlier capture tooling and the screen crops in `assets/` (apart from
`land.json` and `pigeon.svg`) are retained for provenance. They are not
needed for this cut.
