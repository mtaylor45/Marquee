#!/usr/bin/env bash
# Update a native Marquee install: pull the latest code from the checkout's
# upstream branch and rebuild the server, the web app and (when it changed)
# the worker.
#
#   scripts/update.sh           pull and rebuild if there is anything new
#   scripts/update.sh --check   only say whether an update is available
#   scripts/update.sh --force   rebuild even when already up to date
#
# Restarting needs root, so this script only asks for it: on success it
# leaves <project>/update/restart-needed, and marquee-update.service (which
# runs this script) restarts marquee and marquee-worker. To do the whole
# thing from a shell:  sudo systemctl start marquee-update
#
# Progress goes to stdout and, with MARQUEE_PROJECT set, to
# <project>/update/update.log and status.json for the About page.

# Everything runs inside main so that `git pull` can safely rewrite this file.
main() {
  set -Eeuo pipefail
  local mode=update
  case "${1:-}" in
    --check) mode=check ;;
    --force) mode=force ;;
    "") ;;
    *) echo "usage: $0 [--check|--force]" >&2; return 2 ;;
  esac

  SRC="${MARQUEE_SRC:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
  STATE=""
  # A check reports to the terminal only.
  if [ -n "${MARQUEE_PROJECT:-}" ] && [ "$mode" != check ]; then
    STATE="$MARQUEE_PROJECT/update"
    mkdir -p "$STATE"
    # The About page asks for a rebuild when the code was pulled but the
    # running server is older.
    if grep -q '"force": *true' "$STATE/request" 2>/dev/null; then mode=force; fi
    # Taking the request stops the path unit from starting us again.
    rm -f "$STATE/request" "$STATE/restart-needed"
    exec > >(tee "$STATE/update.log") 2>&1
  fi
  cd "$SRC"

  # Tools installed per user (rustup, nvm) aren't on a service's PATH.
  export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"
  # shellcheck disable=SC1091
  [ -s "$HOME/.nvm/nvm.sh" ] && . "$HOME/.nvm/nvm.sh" >/dev/null
  # Optional local overrides, e.g. PATH or NODE_OPTIONS.
  # shellcheck disable=SC1091
  [ -f /etc/marquee/update.env ] && . /etc/marquee/update.env

  STEP="Starting"
  trap 'fail "$STEP failed (exit $?). See the log above."' ERR

  step "Checking for updates"
  local upstream old new
  upstream=$(git rev-parse --abbrev-ref --symbolic-full-name '@{u}')
  git fetch --quiet "${upstream%%/*}"
  old=$(git rev-parse HEAD)
  new=$(git rev-parse '@{u}')
  local behind
  behind=$(git rev-list --count "HEAD..@{u}")
  echo "On $(git rev-parse --short HEAD); $upstream is at $(git rev-parse --short '@{u}') ($behind new commit(s))."

  if [ "$mode" = check ]; then
    [ "$behind" -gt 0 ] && git log --oneline --first-parent "HEAD..@{u}"
    return 0
  fi
  if [ "$behind" -eq 0 ] && [ "$mode" != force ]; then
    status done "Already up to date." "$old"
    echo "Already up to date."
    return 0
  fi

  if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
    fail "The checkout in $SRC has local changes. Commit or discard them, then try again."
    return 1
  fi

  need cargo "Install Rust with rustup for this user."
  need npm "Install Node.js 22.18 or newer."

  step "Downloading $behind change(s)"
  git pull --ff-only --quiet
  new=$(git rev-parse HEAD)
  git log --oneline --first-parent "$old..$new" || true

  step "Building the server"
  cargo build --release -p marquee-server

  step "Building the web app"
  (cd web && npm ci --no-audit --no-fund && npm run build)

  if [ -x .venv-worker/bin/pip ] && ! git diff --quiet "$old" "$new" -- worker; then
    step "Updating the worker"
    .venv-worker/bin/pip install --quiet ./worker
  fi

  trap - ERR
  if [ -n "$STATE" ]; then
    touch "$STATE/restart-needed"
  fi
  status restarting "Built $(git rev-parse --short HEAD). Restarting Marquee…" "$new"
  echo "Done. Restart to run it: sudo systemctl restart marquee marquee-worker"
}

json_str() { local s=${1//\\/\\\\}; s=${s//\"/\\\"}; printf '"%s"' "$s"; }

# status <state> <message> [target commit]
status() {
  [ -n "$STATE" ] || return 0
  local tmp="$STATE/status.json.tmp"
  printf '{"state":%s,"message":%s,"step":%s,"target":%s,"updated_at":%s}\n' \
    "$(json_str "$1")" "$(json_str "$2")" "$(json_str "${STEP:-}")" \
    "$(json_str "${3:-}")" "$(json_str "$(date -u +%Y-%m-%dT%H:%M:%SZ)")" > "$tmp"
  mv "$tmp" "$STATE/status.json"
}

step() {
  STEP="$1"
  echo "==> $1"
  status running "$1…"
}

fail() {
  echo "ERROR: $1" >&2
  status failed "$1"
}

need() {
  command -v "$1" >/dev/null || { fail "$1 isn't installed or isn't on PATH. $2"; exit 1; }
}

main "$@"; exit $?
