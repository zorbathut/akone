#!/usr/bin/env bash
# Sets Akone's one version, or checks it. `scripts/version-set.sh VERSION` writes VERSION into every file that holds it (the workspace's `Cargo.toml`, the front end's `package.json` and `package-lock.json`) and brings `Cargo.lock` along with `cargo update -w`. `scripts/version-set.sh --check [VERSION]` changes nothing: it fails unless every one of those files, `Cargo.lock` included, holds VERSION (by default the workspace's), and prints the version. The release workflow checks a tag `vVERSION` with it.
#
# A version is MAJOR.MINOR.PATCH, without a pre-release suffix, minor and patch under 1000 and major under 2100: Android's versionCode is Tauri's major·1000000 + minor·1000 + patch, which a larger part would make collide or overflow, and two pre-releases of one version would share.
set -euo pipefail

repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)

usage() {
    echo "usage: scripts/version-set.sh VERSION | --check [VERSION]" >&2
    exit 2
}

version_valid() {
    local major minor patch
    if [[ ! "$1" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]; then
        echo "version-set.sh: $1 is not MAJOR.MINOR.PATCH (digits only, no suffix)" >&2
        return 1
    fi
    major=${BASH_REMATCH[1]} minor=${BASH_REMATCH[2]} patch=${BASH_REMATCH[3]}
    if [ "${#major}" -gt 4 ] || [ "$major" -ge 2100 ] || [ "${#minor}" -gt 3 ] || [ "${#patch}" -gt 3 ]; then
        echo "version-set.sh: $1 does not fit Android's versionCode: minor and patch must be under 1000, major under 2100" >&2
        return 1
    fi
}

# Each place the version is written, one `<place> <version>` line each.
versions_read() {
    awk '/^\[/ { section = $0 } section == "[workspace.package]" && /^version = "/ { split($0, part, "\""); print "Cargo.toml " part[2] }' "$repo/Cargo.toml"
    # The workspace's own crates are the packages Cargo.lock gives no source.
    awk '
        function flush() { if (name != "" && source == 0) print "Cargo.lock:" name " " version }
        /^\[\[package\]\]$/ { flush(); name = ""; version = ""; source = 0 }
        /^name = "/ { split($0, part, "\""); name = part[2] }
        /^version = "/ { split($0, part, "\""); version = part[2] }
        /^source = "/ { source = 1 }
        END { flush() }
    ' "$repo/Cargo.lock"
    node -e '
        const fs = require("node:fs");
        const app = process.argv[1];
        const pkg = JSON.parse(fs.readFileSync(`${app}/package.json`, "utf8"));
        const lock = JSON.parse(fs.readFileSync(`${app}/package-lock.json`, "utf8"));
        console.log(`app/package.json ${pkg.version}`);
        console.log(`app/package-lock.json ${lock.version}`);
        console.log(`app/package-lock.json:packages[""] ${lock.packages[""].version}`);
    ' "$repo/app"
}

check() {
    local expected=$1 lines place version wrong=0
    lines=$(versions_read)
    if [ -z "$expected" ]; then
        expected=$(sed -n 's/^Cargo.toml //p' <<<"$lines")
    fi
    version_valid "$expected"
    if [ "$(grep -c '^Cargo.toml ' <<<"$lines")" -ne 1 ] || [ "$(grep -c '^Cargo.lock:' <<<"$lines")" -eq 0 ]; then
        echo "version-set.sh: cannot find the workspace's version in Cargo.toml and its crates in Cargo.lock:" >&2
        echo "$lines" >&2
        return 1
    fi
    while read -r place version; do
        if [ "$version" != "$expected" ]; then
            echo "version-set.sh: $place holds $version, not $expected" >&2
            wrong=1
        fi
    done <<<"$lines"
    if [ "$wrong" -ne 0 ]; then
        return 1
    fi
    echo "$expected"
}

case "${1:-}" in
    --check)
        [ $# -le 2 ] || usage
        check "${2:-}"
        ;;
    "" | -*)
        usage
        ;;
    *)
        [ $# -eq 1 ] || usage
        version_valid "$1"
        sed -i "/^\[workspace.package\]$/,/^\[/ s/^version = \".*\"$/version = \"$1\"/" "$repo/Cargo.toml"
        (cd "$repo/app" && npm version "$1" --no-git-tag-version --allow-same-version >/dev/null)
        cargo update -w --manifest-path "$repo/Cargo.toml"
        check "$1" >/dev/null
        echo "version-set.sh: every file now holds $1" >&2
        ;;
esac
