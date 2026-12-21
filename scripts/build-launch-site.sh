#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
python=${PYTHON_FOR_FILM:-/usr/bin/python3}
"$python" -B launch-film/build.py site/assets launch tour
# Fallbacks for browsers built without H.264/AAC support.
for film in launch tour; do
  ffmpeg -y -nostdin -v error -i "site/assets/$film.mp4" -map 0:v -map 0:a \
    -vf scale=1280:720 -c:v libvpx-vp9 -deadline good -cpu-used 5 -row-mt 1 \
    -threads 4 -crf 28 -b:v 0 -c:a libopus -b:a 96k "site/assets/$film.webm"
done
"$python" -B scripts/check-launch-site.py site
