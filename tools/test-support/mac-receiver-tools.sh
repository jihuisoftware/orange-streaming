#!/bin/sh
# Decoder tools for isolated CI receivers only. No package-manager upgrade
# or system install. The desktop and packaged workers do not use this path.
set -eu

verify_tools() {
    bin=$1
    test -x "$bin/ffmpeg" && test -x "$bin/ffprobe" || return 1
    "$bin/ffprobe" -version >/dev/null || return 1
    "$bin/ffmpeg" -hide_banner -protocols 2>/dev/null | grep -Eq '^[[:space:]]+rtmp$' || return 1
    "$bin/ffmpeg" -hide_banner -decoders 2>/dev/null | grep -Eq '[[:space:]]h264[[:space:]]' || return 1
    "$bin/ffmpeg" -hide_banner -decoders 2>/dev/null | grep -Eq '[[:space:]]aac[[:space:]]' || return 1
    "$bin/ffmpeg" -nostdin -v error -xerror -f lavfi -i 'sine=frequency=733:sample_rate=48000:duration=0.1' \
        -ar 48000 -ac 1 -f s16le - >/dev/null || return 1
    "$bin/ffmpeg" -nostdin -v error -xerror -f lavfi -i 'color=black:size=32x32:duration=0.1' \
        -vf scale=8:8:flags=area -pix_fmt rgb24 -fps_mode passthrough -f rawvideo - >/dev/null || return 1
}

if [ "$#" -eq 2 ] && [ "$1" = --check ]; then
    verify_tools "$2"
    exit $?
fi
test "$#" -eq 0
test "$(uname -s)" = Darwin
: "${GITHUB_ENV:?missing GitHub environment file}"
: "${RUNNER_TEMP:?missing runner temp directory}"

system=$(command -v ffmpeg || true)
if [ -n "$system" ] && verify_tools "${system%/*}"; then
    printf 'FFMPEG_BIN=%s\n' "${system%/*}" >> "$GITHUB_ENV"
    exit 0
fi

# Keep the source and binaries under the job's temporary directory.
# Pin the official source archive. Verify it before unpacking or executing.
work=$(mktemp -d "$RUNNER_TEMP/orange-receiver.XXXXXXXX")
cd "$work"
archive=ffmpeg-9.1.tar.xz
expected=1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
curl --fail --silent --show-error --retry 2 --connect-timeout 15 --max-time 90 \
    --proto '=https' -o "$archive" "https://ffmpeg.org/releases/$archive"
printf '%s  %s\n' "$expected" "$archive" | shasum -a 256 -c -
tar -xf "$archive"
cd ffmpeg-9.1
# Only the protocols, demuxers, filters and codecs used by the independent
# playlist and timer tests. Neither Homebrew nor an assembler is required.
./configure --disable-autodetect --disable-x86asm --disable-everything \
    --disable-doc --disable-debug --disable-ffplay --disable-shared --enable-static \
    --enable-network --enable-protocol=file,pipe,rtmp,tcp \
    --enable-demuxer=mov,flv,wav,aac,h264 --enable-muxer=flv,mp4,null,rawvideo,s16le,wav \
    --enable-parser=h264,aac --enable-bsf=aac_adtstoasc,extract_extradata,h264_mp4toannexb \
    --enable-decoder=h264,aac,pcm_s16le,rawvideo,wrapped_avframe \
    --enable-encoder=rawvideo,pcm_s16le,wrapped_avframe --enable-indev=lavfi \
    --enable-filter=scale,format,aresample,aformat,anull,null,trim,atrim,sine,color
make -j 4 -s ffmpeg ffprobe
verify_tools "$PWD"
printf 'FFMPEG_BIN=%s\n' "$PWD" >> "$GITHUB_ENV"
