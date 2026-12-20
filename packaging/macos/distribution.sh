# Sourced by build.sh only for explicit --distribute builds. Never trace credentials.
check_distribution_config() {
    case "${ORANGE_MAC_SIGN_ID:-}" in
        ''|*[!A-Fa-f0-9]*) echo "Expected a Developer ID Application certificate fingerprint." >&2; return 2 ;;
    esac
    case "${ORANGE_MAC_TEAM_ID:-}" in
        ''|*[!A-Z0-9]*) echo "Expected an Apple team identifier." >&2; return 2 ;;
    esac
    case "${ORANGE_MAC_NOTARY_PROFILE:-}" in
        ''|-*|*[!A-Za-z0-9_.-]*) echo "Expected a simple keychain profile name." >&2; return 2 ;;
    esac
    if [ "${#ORANGE_MAC_SIGN_ID}" != 40 ] || [ "${#ORANGE_MAC_TEAM_ID}" != 10 ]; then
        echo "Invalid signing fingerprint or team identifier length." >&2
        return 2
    fi
}

check_identity() {
    details=$(codesign -d --verbose=4 "$1" 2>&1)
    printf '%s\n' "$details" | grep -Fqx "TeamIdentifier=$ORANGE_MAC_TEAM_ID"
    printf '%s\n' "$details" | grep -q '^Authority=Developer ID Application:'
    printf '%s\n' "$details" | grep -q '^Timestamp=.'
    printf '%s\n' "$details" | grep -q 'flags=.*(.*runtime'
}

sign_distribution() {
    plutil -lint packaging/macos/capture.entitlements
    codesign --force --sign "$ORANGE_MAC_SIGN_ID" --options runtime --timestamp "$app/Contents/MacOS/orange-avatar-worker"
    check_identity "$app/Contents/MacOS/orange-avatar-worker"
    for code in "$app/Contents/MacOS/orange-media-worker" "$app"; do
        codesign --force --sign "$ORANGE_MAC_SIGN_ID" --options runtime --timestamp \
            --entitlements packaging/macos/capture.entitlements "$code"
        check_identity "$code"
    done
}

notarize_distribution() (
    # Upload only a verified .app. Logs, test recordings, scenes and profile
    # backups stay outside the archive. Repack after stapling.
    work=$(mktemp -d "$out/notary.XXXXXXXX")
    trap 'rm -f "$work/submission.zip" "$work/result.json"' EXIT
    codesign --verify --deep --strict "$app"
    ditto -c -k --keepParent "$app" "$work/submission.zip"
    xcrun notarytool submit "$work/submission.zip" --keychain-profile "$ORANGE_MAC_NOTARY_PROFILE" \
        --wait --output-format json > "$work/result.json"
    status=$(plutil -extract status raw -o - "$work/result.json")
    if [ "$status" != Accepted ]; then
        echo "Apple did not accept this submission. See notarytool history." >&2
        exit 1
    fi
    xcrun stapler staple "$app"
    xcrun stapler validate "$app"
    codesign --verify --deep --strict "$app"
    spctl --assess --type execute "$app"
    archive="OrangeStreaming-$version-$arch-notarized.zip"
    mkdir "$work/release"
    ditto -c -k --keepParent "$app" "$work/release/$archive"
    (cd "$work/release" && shasum -a 256 "$archive" > "$archive.sha256")
    mv "$work/result.json" "$out/notary.json"
    mv "$work/release" "$out/distribution"
    printf 'Notarized application archive: %s/distribution/%s\n' "$out" "$archive"
)
