#!/usr/bin/env bash
# Runs the app's self-drive `stats` script (`app/src/selfdrive.ts`) on a throwaway store: `scripts/selfdrive-stats.sh <absolute shots dir>`. The scene (`selfdrive_scene_stats_write` in `app/src-tauri/tests/selfdrive_scene.rs`) is a store written with the core's test clock, dated back from now: about a year of Anki history in two decks, imported and handed over four weeks ago, and Shuhari reviews since (the app's own reviews would be scripted, which the statistics leave out). The app must be built for self-driving first (`app/src-tauri/src/selfdrive.rs` says how), at `target/selfdrive/debug/shuhari-app`.
#
# Everything but the snapshots and the app's log lives in a temporary directory under `target/selfdrive/`, deleted at the end. The store is never set up to sync, and the run does not allow syncing. The app runs under its own Xvfb display from :120 up, for at most five minutes. Exits with the app's status (1 when the script failed), or 1 when the page reported a CSP violation.
set -euo pipefail

repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
shots=${1:?usage: $0 <absolute shots dir>}
[[ "$shots" = /* ]] || { echo "selfdrive-stats.sh: give the shots directory as an absolute path" >&2; exit 2; }
mkdir -p "$shots"
app="$repo/target/selfdrive/debug/shuhari-app"
[ -x "$app" ] || { echo "selfdrive-stats.sh: no $app; build it as app/src-tauri/src/selfdrive.rs says" >&2; exit 2; }

# Under the self-drive build, never in /tmp: a small RAM disk shared by every session on this machine.
mkdir -p "$repo/target/selfdrive"
work=$(mktemp -d "$repo/target/selfdrive/stats-work.XXXXXX")
trap 'rm -rf "$work"' EXIT

SHUHARI_SELFDRIVE_SCENE_OUT="$work/scene" cargo test --quiet --manifest-path "$repo/Cargo.toml" -p shuhari-app --test selfdrive_scene -- --ignored --exact selfdrive_scene_stats_write >"$work/scene.log" 2>&1 || { cat "$work/scene.log" >&2; exit 1; }

status=0
SHUHARI_DATA_DIR="$work/scene/store" SHUHARI_SELFDRIVE="stats" SHUHARI_SELFDRIVE_SHOTS="$shots" WEBKIT_DISABLE_COMPOSITING_MODE=1 \
    env -u WAYLAND_DISPLAY GDK_BACKEND=x11 timeout 300 xvfb-run -a -n 120 "$app" >"$shots/app.log" 2>&1 || status=$?
if grep -q '\[csp\]' "$shots/app.log"; then
    echo "selfdrive-stats.sh: the page reported a CSP violation (see $shots/app.log)" >&2
    [ "$status" -ne 0 ] || status=1
fi
echo "selfdrive-stats.sh: the app exited with $status; snapshots and the app's log in $shots" >&2
exit "$status"
