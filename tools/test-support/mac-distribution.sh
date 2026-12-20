#!/bin/sh
# Simulated commands only. No Apple tools, signing identity, app or network needed.
set -eu
if [ "$#" -eq 1 ]; then
    mkdir "$1"
    for mode in missing identity timestamp submit rejected staple validate assess repack accepted; do
        mkdir "$1/$mode"
        result=0
        sh "$0" "$1/$mode" "$mode" || result=$?
        if [ "$mode" = accepted ]; then
            test "$result" = 0
            test -s "$1/$mode/distribution/OrangeStreaming-1.2.3-arm64-notarized.zip.sha256"
            test -s "$1/$mode/notary.json"
            grep -qx stapled "$1/$mode/distribution/OrangeStreaming-1.2.3-arm64-notarized.zip"
        else
            test "$result" != 0
            test ! -e "$1/$mode/distribution"
        fi
        case "$mode" in
            missing|identity|timestamp) test ! -e "$1/$mode/submitted" ;;
            *) test -s "$1/$mode/submitted" ;;
        esac
        if [ "$mode" != missing ]; then
            test "$(head -n 1 "$1/$mode/order")" = orange-avatar-worker
        fi
    done
    echo 'Passed 10 simulated macOS distribution paths'
    exit
fi
test "$#" = 2
. ./packaging/macos/distribution.sh
out=$1
mode=$2
app="$out/Orange Streaming.app"
arch=arm64
version=1.2.3
ORANGE_MAC_TEAM_ID=DEMO123456
ORANGE_MAC_SIGN_ID=1234567890123456789012345678901234567890
ORANGE_MAC_NOTARY_PROFILE=demo
if [ "$mode" = missing ]; then ORANGE_MAC_SIGN_ID=''; fi
codesign() {
    case "$1" in
        --verify) test "$(wc -l < "$out/order")" -eq 3 ;;
        --force)
            case "$*" in *'--options runtime --timestamp'*) ;; *) return 1 ;; esac
            for arg in "$@"; do last=$arg; done
            if [ "$last" != "$app/Contents/MacOS/orange-avatar-worker" ]; then
                case "$*" in *'--entitlements packaging/macos/capture.entitlements'*) ;; *) return 1 ;; esac
            fi
            basename "$last" >> "$out/order" ;;
        -d)
            if [ "$mode" = identity ]; then echo TeamIdentifier=OTHER; else echo TeamIdentifier=DEMO123456; fi
            echo 'Authority=Developer ID Application: Demo'
            echo 'flags=0x10000(runtime)'
            if [ "$mode" != timestamp ]; then echo Timestamp=sample; fi ;;
        *) return 1 ;;
    esac
}
plutil() {
    if [ "$1" = -extract ]; then
        if [ "$mode" = rejected ]; then echo Invalid; else echo Accepted; fi
    else
        test "$1" = -lint
    fi
}
ditto() {
    test "$4" = "$app"
    if [ -f "$out/stapled" ]; then
        test "$mode" != repack
        echo stapled > "$5"
    else
        echo candidate > "$5"
    fi
}
xcrun() {
    case "$1/$2" in
        notarytool/submit)
            grep -qx candidate "$3"
            echo test > "$out/submitted"
            test "$mode" != submit
            echo '{}' ;;
        stapler/staple) test "$mode" != staple; echo ok > "$out/stapled" ;;
        stapler/validate) test "$mode" != validate ;;
        *) return 1 ;;
    esac
}
spctl() { test "$mode" != assess; }
shasum() { test -s "$3"; echo sample; }
check_distribution_config
sign_distribution
notarize_distribution
