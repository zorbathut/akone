#!/usr/bin/env bash
# Signs the release APK with the release key, which never leaves this machine. Run it in your own terminal: apksigner asks for the keystore's password there.
#
#   scripts/android-sign.sh vX.Y.Z
#       The release: downloads the unsigned APK from the tag's draft GitHub Release and checks it against the draft's SHA256SUMS, signs it, uploads it as akone-X.Y.Z-android-aarch64.apk with SHA256SUMS naming it in place of the unsigned one, and deletes the unsigned APK from the draft. Run again after a run cut short, it finishes the job: a signed APK already on the draft that matches its SHA256SUMS and the release certificate is kept, and the unsigned one deleted.
#   scripts/android-sign.sh --apk UNSIGNED.apk --out SIGNED.apk
#       Signs a local file and uploads nothing: for trying the signing on an APK built here.
#
# Either way it checks, with `aapt2` from the build-tools pinned in `android-versions`, that the APK is the release app (`org.akoneacademy.app`, not debuggable, at the tag's version for a release), since the draft is not trusted; and its 16 KB alignment (`zipalign -c -P 16`) rather than aligning it again, since `zipalign -p` would undo the 16 KB alignment newer phones need; it aligns with `-P 16` only when the check fails. It signs with `apksigner` from the same build-tools, which asks for the keystore's password itself, so the password is never stored or on a command line, then checks with `apksigner verify --print-certs` that the APK's one signer is the certificate whose SHA-256 fingerprint is committed in `android-release-cert.sha256`, so that a swapped key is caught. It refuses while that file holds its placeholder.
#
# With `--apk` only, three variables stand in for the release key, for trying the script with a throwaway one: AKONE_SIGN_KEYSTORE (the PKCS12 keystore, by default ~/.config/akone/android-release.p12), AKONE_SIGN_CERT_SHA256 (the fingerprint expected in place of the committed one) and AKONE_SIGN_KS_PASS (the password, in apksigner's `--ks-pass` form, such as `file:PATH`, in place of its prompt). A release refuses all three.
set -euo pipefail

repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
keystore_default="$HOME/.config/akone/android-release.p12"
key_alias=akone
package=org.akoneacademy.app

fail() {
    echo "android-sign.sh: $*" >&2
    exit 1
}

usage() {
    echo "usage: scripts/android-sign.sh vX.Y.Z | --apk UNSIGNED.apk --out SIGNED.apk" >&2
    exit 2
}

# A fingerprint as apksigner prints it: lowercase hex without colons, as keytool's uppercase, colon-separated form becomes.
fingerprint_normal() {
    tr -d ':[:space:]' <<<"$1" | tr '[:upper:]' '[:lower:]'
}

fingerprint_committed() {
    local file="$repo/scripts/android-release-cert.sha256" lines fingerprint
    lines=$(grep -v -e '^#' -e '^[[:space:]]*$' "$file" || true)
    fingerprint=$(fingerprint_normal "$lines")
    if [[ ! "$fingerprint" =~ ^[0-9a-f]{64}$ ]]; then
        fail "$file holds no release certificate fingerprint (${lines:-nothing}); the release key has not been set up (CLAUDE.md, \"Releases\")"
    fi
    echo "$fingerprint"
}

# apk_check APK [VERSION]: the release app, not debuggable, at VERSION when one is given.
apk_check() {
    local apk=$1 version=${2:-} badging
    badging=$("$aapt2" dump badging "$apk") || fail "aapt2 cannot read $apk"
    grep -q "^package: name='$package' " <<<"$badging" || fail "$apk is not $package: $(head -n 1 <<<"$badging")"
    if [ -n "$version" ] && ! grep -q "^package: .* versionName='$version' " <<<"$badging"; then
        fail "$apk is not version $version: $(head -n 1 <<<"$badging")"
    fi
    if grep -q '^application-debuggable' <<<"$badging"; then
        fail "$apk is debuggable"
    fi
}

# cert_check SIGNED FINGERPRINT: SIGNED verifies, with one signer, whose certificate is FINGERPRINT.
cert_check() {
    local signed=$1 fingerprint=$2 certs signers digest
    certs=$("$apksigner" verify --print-certs "$signed") || fail "$signed does not verify"
    signers=$(grep -c '^Signer #[0-9]* certificate SHA-256 digest: ' <<<"$certs" || true)
    digest=$(sed -n 's/^Signer #1 certificate SHA-256 digest: //p' <<<"$certs")
    if [ "$signers" -ne 1 ] || [ "$digest" != "$fingerprint" ]; then
        echo "android-sign.sh: $signed is signed by a certificate other than the expected $fingerprint:"$'\n'"$certs" >&2
        return 1
    fi
}

# sign_apk UNSIGNED SIGNED KEYSTORE FINGERPRINT VERSION [KS_PASS]
sign_apk() {
    local unsigned=$1 signed=$2 keystore=$3 fingerprint=$4 version=$5 ks_pass=${6:-} input=$1
    [ -f "$keystore" ] || fail "no keystore at $keystore"
    if "$apksigner" verify "$unsigned" >/dev/null 2>&1; then
        fail "$unsigned is already signed"
    fi
    apk_check "$unsigned" "$version"
    if ! "$zipalign" -c -P 16 4 "$unsigned"; then
        echo "android-sign.sh: $unsigned is not 16 KB aligned; aligning it with -P 16" >&2
        input="$signed.aligned"
        "$zipalign" -f -P 16 4 "$unsigned" "$input"
    fi
    "$zipalign" -c -P 16 -v 4 "$input" >/dev/null || fail "$input is not 16 KB aligned"
    local pass_args=()
    if [ -n "$ks_pass" ]; then
        pass_args=(--ks-pass "$ks_pass")
    fi
    "$apksigner" sign --ks "$keystore" --ks-type PKCS12 --ks-key-alias "$key_alias" "${pass_args[@]}" --out "$signed" "$input"
    if [ "$input" != "$unsigned" ]; then
        rm -f "$input"
    fi
    if ! cert_check "$signed" "$fingerprint"; then
        rm -f "$signed" "$signed.idsig"
        fail "deleted $signed"
    fi
    "$zipalign" -c -P 16 4 "$signed" || fail "$signed lost its 16 KB alignment in signing"
    # apksigner writes the v4 signature beside the APK; nothing here installs incrementally.
    rm -f "$signed.idsig"
    echo "android-sign.sh: signed $signed with the certificate $fingerprint" >&2
}

# The build-tools pinned in android-versions, and the JDK apksigner runs on; no NDK.
# shellcheck source=android-homes.sh
source "$repo/scripts/android-homes.sh"
export PATH="$JAVA_HOME/bin:$PATH"
build_tools="$ANDROID_HOME/build-tools/$(sed -n 's/^build-tools=//p' "$repo/scripts/android-versions")"
apksigner="$build_tools/apksigner"
zipalign="$build_tools/zipalign"
aapt2="$build_tools/aapt2"
[ -x "$apksigner" ] && [ -x "$zipalign" ] && [ -x "$aapt2" ] || fail "no apksigner, zipalign and aapt2 in $build_tools; install the pinned build-tools with sdkmanager"

overrides=()
for name in AKONE_SIGN_KEYSTORE AKONE_SIGN_CERT_SHA256 AKONE_SIGN_KS_PASS; do
    if [ -n "${!name:-}" ]; then
        overrides+=("$name")
    fi
done

case "${1:-}" in
    --apk)
        [ $# -eq 4 ] && [ "$3" = --out ] || usage
        unsigned=$2 signed=$4
        [ -f "$unsigned" ] || fail "no APK at $unsigned"
        [ ! -e "$signed" ] || fail "$signed exists; not overwriting it"
        if [ ${#overrides[@]} -gt 0 ]; then
            echo "android-sign.sh: ################################################################" >&2
            echo "android-sign.sh: NOT THE RELEASE KEY: ${overrides[*]} in effect; this signature is for trying the script only" >&2
            echo "android-sign.sh: ################################################################" >&2
        fi
        if [ -n "${AKONE_SIGN_CERT_SHA256:-}" ]; then
            fingerprint=$(fingerprint_normal "$AKONE_SIGN_CERT_SHA256")
            [[ "$fingerprint" =~ ^[0-9a-f]{64}$ ]] || fail "AKONE_SIGN_CERT_SHA256 is not a SHA-256 fingerprint: $AKONE_SIGN_CERT_SHA256"
        else
            fingerprint=$(fingerprint_committed)
        fi
        sign_apk "$unsigned" "$signed" "${AKONE_SIGN_KEYSTORE:-$keystore_default}" "$fingerprint" "" "${AKONE_SIGN_KS_PASS:-}"
        ;;
    v*)
        [ $# -eq 1 ] || usage
        if [ ${#overrides[@]} -gt 0 ]; then
            fail "${overrides[*]} set: a release is signed only with the release key and the committed fingerprint"
        fi
        tag=$1
        version=${tag#v}
        [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "$tag is not vMAJOR.MINOR.PATCH"
        fingerprint=$(fingerprint_committed)
        # gh finds the repository from the checkout's remote.
        cd "$repo"
        draft=$(gh release view "$tag" --json isDraft --jq .isDraft) || fail "gh could not read the release $tag (none for the tag, or gh failed; its error is above)"
        [ "$draft" = true ] || fail "the release $tag is not a draft; a published release is not changed"
        assets=$(gh release view "$tag" --json assets --jq '.assets[].name') || fail "gh could not list the release $tag's files"
        unsigned_name="akone-$version-android-aarch64-unsigned.apk"
        signed_name="akone-$version-android-aarch64.apk"
        has() { grep -qx "$1" <<<"$assets"; }
        has SHA256SUMS || fail "the draft $tag has no SHA256SUMS"
        work=$(mktemp -d "$repo/target/android-sign.XXXXXX")
        trap 'rm -rf "$work"' EXIT
        signed_done=false
        if has "$signed_name"; then
            # A run cut short after its upload: keep its signed APK if it is the one SHA256SUMS names and the release key signed it.
            gh release download "$tag" --pattern "$signed_name" --pattern SHA256SUMS --dir "$work" || fail "gh could not download $signed_name and SHA256SUMS"
            if (cd "$work" && grep "  $signed_name\$" SHA256SUMS | sha256sum --check --strict --status -) && cert_check "$work/$signed_name" "$fingerprint"; then
                apk_check "$work/$signed_name" "$version"
                signed_done=true
                echo "android-sign.sh: the draft already holds $signed_name, signed and summed" >&2
            else
                has "$unsigned_name" || fail "the draft's $signed_name does not match its SHA256SUMS or the release certificate, and there is no $unsigned_name to sign again"
                echo "android-sign.sh: the draft's $signed_name does not match its SHA256SUMS or the release certificate; signing again" >&2
                rm -f "$work/$signed_name" "$work/SHA256SUMS"
            fi
        fi
        if [ "$signed_done" = false ]; then
            has "$unsigned_name" || fail "the draft $tag has no $unsigned_name"
            gh release download "$tag" --pattern "$unsigned_name" --pattern SHA256SUMS --dir "$work" || fail "gh could not download $unsigned_name and SHA256SUMS"
            (cd "$work" && grep "  $unsigned_name\$" SHA256SUMS | sha256sum --check --strict -) || fail "$unsigned_name does not match the draft's SHA256SUMS"
            sign_apk "$work/$unsigned_name" "$work/$signed_name" "$keystore_default" "$fingerprint" "$version"
            # SHA256SUMS names the signed APK in place of the unsigned one, which leaves the draft.
            (cd "$work" && { grep -v -e "  $unsigned_name\$" -e "  $signed_name\$" SHA256SUMS; sha256sum "$signed_name"; } | LC_ALL=C sort -k 2 >SHA256SUMS.new && mv SHA256SUMS.new SHA256SUMS)
            gh release upload "$tag" "$work/$signed_name" "$work/SHA256SUMS" --clobber || fail "gh could not upload $signed_name and SHA256SUMS; run the script again"
        fi
        if has "$unsigned_name"; then
            gh release delete-asset "$tag" "$unsigned_name" --yes || fail "gh could not delete $unsigned_name from the draft; run the script again"
        fi
        echo "android-sign.sh: $tag's draft now holds $signed_name" >&2
        ;;
    *)
        usage
        ;;
esac
