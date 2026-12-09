#!/usr/bin/env bash
# Turns the frames from record.mjs (desktop) and mrecord.mjs (phone) into the feature guide clips.
# Needs ffmpeg with libvpx-vp9 (e.g. `pip install imageio-ffmpeg`).
# Frames are full-range JPEG: convert to tv range bt709, or Chromium fails to decode.
set -e
cd "$(dirname "$0")"
FF=${FFMPEG:-ffmpeg}
OUT=../../glyph-ui/src/lib/pages/guide/clips
enc() {
  "$FF" -v error -y -f concat -safe 0 -i raw/$1/list.txt \
    -vf "$2scale=960:540:flags=lanczos:in_range=pc:out_range=tv:out_color_matrix=bt709,fps=30,format=yuv420p" \
    -c:v libvpx-vp9 -crf 36 -b:v 0 -row-mt 1 -deadline good -cpu-used 3 \
    -colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv -an "$OUT/$1.webm"
}
for n in wrong modes loop taste plugins jam; do enc $n ""; done
enc lyrics "crop=iw*0.78:ih*0.78:iw*0.11:0,"
# Phone clips (mrecord.mjs): 9:16 portrait.
encm() {
  "$FF" -v error -y -f concat -safe 0 -i rawm/$1/list.txt     -vf "scale=540:960:flags=lanczos:in_range=pc:out_range=tv:out_color_matrix=bt709,fps=30,format=yuv420p"     -c:v libvpx-vp9 -crf 36 -b:v 0 -row-mt 1 -deadline good -cpu-used 3     -colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv -an "$OUT/$1-phone.webm"
}
for n in wrong lyrics loop taste modes plugins jam; do encm $n; done
