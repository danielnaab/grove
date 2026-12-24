#!/usr/bin/env bash
# Build grove's fixture world: a throwaway HOME with checkouts in every state grove reports.
#
#   tests/fixtures/world.sh DIR [estate | runner | facts | checks]   # DIR must be empty or absent
#
# Layout (HOME = DIR/home), described for readers in tests/fixtures/README.md:
#
#   home/src/alpha        clean, even with origin; its remote has one commit alpha has not fetched yet
#   home/src/beta         dirty (1 modified, 1 untracked), 2 commits ahead of origin
#   home/src/delta        local only: no remotes
#   home/src/epsilon      a remote that cannot be fetched, never fetched
#   home/src/gamma        clean, 1 behind origin; production on host "testhost"
#   home/src/worktrees/gamma/feature   gamma's worktree on branch "feature", no upstream
#   home/src/notes        not a git checkout (skipped silently)
#   home/src/scratch      a checkout matched by [discover] ignore
#   home/.workstation     the config repo: grove/grove.toml committed, plus an uncommitted edit
#   remotes/*.git         bare remotes. Clones use https://git.example.org/daniel/NAME.git, which a
#                         repo-local url.insteadOf maps to these, so forge pages and fetches both work offline.
#
#
# With `estate`, the world also has providers, consumers and host reports for `grove rollout` and `grove here`
# (see the end of this file and tests/fixtures/README.md). With `runner`, it has pot runners' status files
# (pot-runner-status/1) and a checkout of the repository they run (runner.md, tests/runner.rs). With `facts`, it
# has repositories that commit `*.facts.json` documents (repository facts: facts.md, tasks.md, tests/facts.rs). With
# `checks`, it has gate results as git notes on trees and the exports that name the recipes (checks.md, tests/checks.rs).
#
# Every commit has a fixed author, committer and date, so commit IDs are the same on every run (except the
# estate's ~/.workstation commits, which hold a public key made on each run).
set -euo pipefail

root=${1:?usage: world.sh DIR [estate | runner | facts | checks]}
estate=${2:-}
mkdir -p "$root"
root=$(cd "$root" && pwd -P)
[ -z "$(ls -A "$root")" ] || { echo "world.sh: $root is not empty" >&2; exit 1; }

export HOME="$root/home"
# GIT_CONFIG_COUNT and GIT_CONFIG_PARAMETERS carry config past GIT_CONFIG_GLOBAL (an agent's commit signing, for
# one), and a signed commit's ID changes on every run
unset GIT_CONFIG_COUNT GIT_CONFIG_PARAMETERS
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_TERMINAL_PROMPT=0 TZ=UTC LC_ALL=C
export GIT_AUTHOR_NAME=Fixture GIT_AUTHOR_EMAIL=fixture@example.org
export GIT_COMMITTER_NAME=Fixture GIT_COMMITTER_EMAIL=fixture@example.org
export GIT_AUTHOR_DATE='2026-11-01T12:00:00Z' GIT_COMMITTER_DATE='2026-11-01T12:00:00Z'

forge=https://git.example.org/daniel/
remotes="$root/remotes"
src="$HOME/src"
mkdir -p "$remotes" "$src" "$src/notes"

g() { git -c init.defaultBranch=main -c advice.detachedHead=false "$@"; }

# commit DIR FILE MESSAGE: write FILE (contents = MESSAGE) and commit it.
commit() {
  printf '%s\n' "$3" >>"$1/$2"
  g -C "$1" add "$2"
  g -C "$1" commit -q -m "$3"
}

# remote NAME: a bare remote seeded with one commit.
remote() {
  local seed="$root/seed-$1"
  g init -q "$seed"
  commit "$seed" README "$1: initial"
  g init -q --bare "$remotes/$1.git"
  g -C "$seed" push -q "$remotes/$1.git" main
  rm -rf "$seed"
}

# clone NAME: clone NAME into ~/src via its forge URL, keeping the insteadOf mapping in the clone.
clone() {
  g -c "url.$remotes/.insteadOf=$forge" clone -q "$forge$1.git" "$src/$1"
  g -C "$src/$1" config "url.$remotes/.insteadOf" "$forge"
  g -C "$src/$1" fetch -q origin # leaves FETCH_HEAD, which a plain clone does not
}

# upstream_commit NAME MESSAGE: someone else pushes a commit to NAME's remote.
upstream_commit() {
  local other="$root/other-$1"
  g clone -q "$remotes/$1.git" "$other"
  commit "$other" README "$2"
  g -C "$other" push -q origin main
  rm -rf "$other"
}

# alpha: clean and even, then someone pushes, so the next `grove sync` brings in one commit, and a gate's result
# (a check/1 note on that commit's tree, in refs/notes/facts/check-1), which it fetches to
# refs/notes/remotes/origin/facts/check-1 (commit facts §3).
remote alpha
clone alpha
upstream_commit alpha "alpha: from elsewhere"
alpha_notes="$root/other-alpha"
g clone -q "$remotes/alpha.git" "$alpha_notes"
printf '%s\n' '{"contract":"check/1","producer":{"tool":"pot","version":"0.15.0"},"export":"gate","kit":"self","params_digest":"sha256-RBNvo1WzZ4oRRq0W9+hknpT7T8If536DEMBg9hyq/4o=","host":"platform-vm","run":"7c1e","outcome":"pass","exit":0,"started_at":"2026-12-24T10:02:11Z","ended_at":"2026-12-24T10:03:40Z"}' \
  | g -C "$alpha_notes" notes --ref refs/notes/facts/check-1 add -F - "$(g -C "$alpha_notes" rev-parse 'HEAD^{tree}')"
g -C "$alpha_notes" push -q origin refs/notes/facts/check-1
rm -rf "$alpha_notes"

# beta: two local commits, one modified file and one untracked file.
remote beta
clone beta
commit "$src/beta" README "beta: local 1"
commit "$src/beta" README "beta: local 2"
echo "uncommitted" >>"$src/beta/README"
echo "scratch" >"$src/beta/notes.txt"

# gamma: one commit behind (already fetched), plus a worktree on a local branch.
remote gamma
clone gamma
upstream_commit gamma "gamma: from elsewhere"
g -C "$src/gamma" fetch -q origin
mkdir -p "$src/worktrees/gamma"
g -C "$src/gamma" worktree add -q -b feature "$src/worktrees/gamma/feature"
commit "$src/worktrees/gamma/feature" FEATURE "gamma: feature work"

# delta: local only.
g init -q "$src/delta"
commit "$src/delta" README "delta: initial"

# epsilon: its remote does not exist, so fetching fails, quickly and offline.
g init -q "$src/epsilon"
commit "$src/epsilon" README "epsilon: initial"
g -C "$src/epsilon" remote add origin "${forge}epsilon.git"
g -C "$src/epsilon" config "url.$remotes/.insteadOf" "$forge"

# scratch: a checkout that [discover] ignore hides.
g init -q "$src/scratch"
commit "$src/scratch" README "scratch: initial"

# The config repo. grove reads HEAD; the working tree has an uncommitted edit that grove must not see.
ws="$HOME/.workstation"
g init -q "$ws"
mkdir -p "$ws/grove"
cat >"$ws/grove/grove.toml" <<'TOML'
version = 1

[discover]
scan = ["~/src/*", "~/src/worktrees/*/*"]
ignore = ["~/src/scratch"]

[tags]
tools = ["alpha", "beta"]
infra = ["gamma"]

[hosts.testhost]
production = ["gamma"]
TOML
g -C "$ws" add grove/grove.toml
g -C "$ws" commit -q -m "grove: config"
printf '\n# draft, not committed\n' >>"$ws/grove/grove.toml"

# ---- runner: pot runners' published status (pot-runner-status/1) and the repository they run. ----
#
#   home/src/meetings   a checkout of https://git.example.org/daniel/meetings, which the runners' jobs check out as
#                       http://10.0.0.5:9001/daniel/meetings: [forges.home] lists 10.0.0.5:9001 among its hosts
#   runner/*.json       status files, from tests/contracts/pot-runner-status-1/ with observed_at set to now:
#     pot-runner.json   stopped.json on testhost: a grant stop (runner.stopped, sign)
#     granted.json      granted-since.json on testhost: granted since, no item
#     remote.json       stopped.json as it is, on platform-vm: shown, never run here
#     oddname.json      stopped.json on testhost, naming the repository "Meetings": the step is manual
if [ "$estate" = runner ]; then
  remote meetings
  clone meetings
  contracts="$(cd "$(dirname "$0")/.." && pwd)/contracts/pot-runner-status-1"
  mkdir -p "$root/runner"
  now=$(date -u +%Y-%m-%dT%H:%M:%SZ)
  fresh() { sed -e "s/\"observed_at\": \"[^\"]*\"/\"observed_at\": \"$now\"/" "$contracts/$1"; }
  fresh stopped.json | sed 's/"host": "platform-vm"/"host": "testhost"/' >"$root/runner/pot-runner.json"
  fresh granted-since.json | sed 's/"host": "platform-vm"/"host": "testhost"/' >"$root/runner/granted.json"
  fresh stopped.json >"$root/runner/remote.json"
  fresh stopped.json | sed -e 's/"host": "platform-vm"/"host": "testhost"/' -e 's/"name": "meetings"/"name": "Meetings"/' \
    >"$root/runner/oddname.json"
  g -C "$ws" checkout -q -- grove/grove.toml
  cat >>"$ws/grove/grove.toml" <<TOML

[hosts.testhost.runners.pot-runner]
status = "$root/runner/pot-runner.json"

[hosts.testhost.runners.granted]
status = "$root/runner/granted.json"

[hosts.testhost.runners.remote]
status = "$root/runner/remote.json"

[hosts.testhost.runners.oddname]
status = "$root/runner/oddname.json"

# another host's runners are not read here
[hosts.otherhost.runners.pot-runner]
status = "/var/lib/pot-runner-status/status.json"

[forges.home]
kind = "forgejo"
url = "https://git.example.org"
hosts = ["10.0.0.5:9001"]
owners = ["daniel"]
TOML
  g -C "$ws" add grove/grove.toml
  g -C "$ws" commit -q -m "grove: runners"
  exit 0
fi

# ---- facts: repositories that commit *.facts.json documents (docs/concepts/repository-facts.md). ----
#
# The transcripts pin today to 2027-01-05 (GROVE_TEST_TODAY, with the test-hooks feature).
#
#   home/src/notebook   a clone of https://git.example.org/daniel/notebook. Its HEAD commits
#                       notebook/tasks/tasks.facts.json (tasks/1, notebook-kit 3.3.0) and the task files it names:
#                         orchestrator-sampling  active, review_on 2027-01-05 (today)
#                         publish-guide          active, due 2027-01-02 (overdue 3 d), review_on 2027-01-10
#                         write-notes            active, due 2027-01-05 (today)
#                         try-search             active, review_on 2027-01-20 (not yet)
#                         pick-host/README.md    completed (not active)
#                       and build/info.facts.json (build-info/1, a contract grove does not know). Its working tree
#                       has an uncommitted edit of the tasks document, and its worktree (branch draft) commits another
#                       one: neither is read.
#   home/src/worktrees/notebook/draft   notebook's worktree
#   home/src/broken     local only: bad.facts.json (not JSON), big.facts.json (over 1 MiB) and
#                       notebook/schema.facts.json (tasks/1 without its tasks): each unknown, partial
#   home/src/stray      a clone of daniel/stray: stray.facts.json, a valid tasks/1 whose surfaced tasks name paths that are not
#                       files at HEAD (../../.ssh/id_ed25519, and a file that is not there): items without a step
#   home/src/plain      local only, no facts files
if [ "$estate" = facts ]; then
  # task ID PATH TITLE STATUS ACTIVE UPDATED DUE REVIEW_ON SURFACE_ON: one tasks/1 task (null dates as null).
  task() {
    j() { if [ "$1" = null ]; then printf null; else printf '"%s"' "$1"; fi; }
    printf '    {"active": %s, "blocked_by": [], "blockers_open": [], "completed": %s, "contexts": [],\n' \
      "$5" "$( [ "$4" = completed ] && j "$6" || j null)"
    printf '     "created": "2026-12-01", "description": "One sentence about %s.", "due": %s, "id": "%s",\n' \
      "$3" "$(j "$7")" "$1"
    printf '     "owner": "The owner", "path": "%s", "priority": null, "project": "tools", "review_on": %s,\n' \
      "$2" "$(j "$8")"
    printf '     "status": "%s", "surface_on": %s, "title": "%s", "updated": "%s"}' "$4" "$(j "$9")" "$3" "$6"
  }
  # tasks_doc TASK...: a tasks/1 document holding the tasks given (each already rendered by task).
  tasks_doc() {
    printf '{\n  "contract": "tasks/1",\n  "producer": {"tool": "notebook-kit", "version": "3.3.0"},\n'
    printf '  "skipped": [],\n  "tasks_path": "notebook/tasks",\n  "tasks": [\n'
    local first=1 t
    for t in "$@"; do
      [ "$first" = 1 ] || printf ',\n'
      first=0
      printf '%s' "$t"
    done
    printf '\n  ]\n}\n'
  }

  remote notebook
  clone notebook
  nb="$src/notebook"
  d="notebook/tasks/2026-12"
  mkdir -p "$nb/$d/pick-host" "$nb/build"
  for f in orchestrator-sampling publish-guide write-notes try-search pick-host/README; do
    printf -- '---\ntitle: %s\n---\n\nThe task %s.\n' "$f" "$f" >"$nb/$d/$f.md"
  done
  tasks_doc \
    "$(task "$d/orchestrator-sampling.md" "$d/orchestrator-sampling.md" "Sample the orchestrator" in-progress true 2026-12-20 null 2027-01-05 2027-01-05)" \
    "$(task "$d/publish-guide.md" "$d/publish-guide.md" "Publish the setup guide" ready true 2026-12-18 2027-01-02 2027-01-10 2027-01-02)" \
    "$(task "$d/write-notes.md" "$d/write-notes.md" "Write the release notes" ready true 2026-12-21 2027-01-05 null 2027-01-05)" \
    "$(task "$d/try-search.md" "$d/try-search.md" "Try full-text search" later true 2026-12-10 null 2027-01-20 2027-01-20)" \
    "$(task "$d/pick-host/README.md" "$d/pick-host/README.md" "Pick a host" completed false 2026-12-15 null 2026-12-01 null)" \
    >"$nb/notebook/tasks/tasks.facts.json"
  printf '{"contract": "build-info/1", "producer": {"tool": "builder", "version": "0.1.0"}, "built": "2026-12-30"}\n' \
    >"$nb/build/info.facts.json"
  g -C "$nb" add notebook build
  g -C "$nb" commit -q -m "notebook: tasks and their facts"
  g -C "$nb" push -q origin main
  mkdir -p "$src/worktrees/notebook"
  g -C "$nb" worktree add -q -b draft "$src/worktrees/notebook/draft"
  tasks_doc "$(task "$d/draft.md" "$d/draft.md" "A draft task" ready true 2026-12-20 2027-01-01 null 2027-01-01)" \
    >"$src/worktrees/notebook/draft/notebook/tasks/tasks.facts.json"
  g -C "$src/worktrees/notebook/draft" commit -q -am "draft: another task"
  tasks_doc "$(task "$d/uncommitted.md" "$d/uncommitted.md" "Not committed" ready true 2026-12-20 2027-01-01 null 2027-01-01)" \
    >"$nb/notebook/tasks/tasks.facts.json"

  g init -q "$src/broken"
  mkdir -p "$src/broken/notebook"
  printf '{"contract": "tasks/1", "tasks": [\n' >"$src/broken/bad.facts.json"
  { printf '{"contract": "big/1", "pad": "'; head -c 1100000 /dev/zero | tr '\0' x; printf '"}\n'; } \
    >"$src/broken/big.facts.json"
  printf '{"contract": "tasks/1", "producer": {"tool": "notebook-kit", "version": "3.3.0"}, "tasks_path": "notebook/tasks", "skipped": []}\n' \
    >"$src/broken/notebook/schema.facts.json"
  g -C "$src/broken" add .
  g -C "$src/broken" commit -q -m "broken: facts grove cannot read"

  remote stray
  clone stray
  tasks_doc \
    "$(task outside ../../.ssh/id_ed25519 "Read a key" ready true 2026-12-20 2027-01-04 null 2027-01-04)" \
    "$(task gone notebook/tasks/gone.md "A task whose file is gone" ready true 2026-12-20 null 2027-01-05 2027-01-05)" \
    >"$src/stray/stray.facts.json"
  g -C "$src/stray" add .
  g -C "$src/stray" commit -q -m "stray: tasks whose paths are not files here"
  g -C "$src/stray" push -q origin main

  g init -q "$src/plain"
  commit "$src/plain" README "plain: initial"
  exit 0
fi

# ---- checks: gate results as git notes on trees, and the exports that say which recipes make them. ----
#
# Commit facts, step 2 (docs/concepts/commit-facts.md): check/1 lines in refs/notes/facts/check-1 on a commit's tree,
# written here with plain `git notes add`, and exports/1 in a committed exports.facts.json. Nothing depends on pot.
#
#   home/src/gated     a clone of daniel/gated. exports/1 (tests/contracts/exports-1/gate.json: gate produces check/1;
#                      meeting-briefing has a required param). HEAD is a merge (--no-ff) of an up-to-date branch, so its
#                      tree is the branch tip's, where the notes are: the result carries. Its local note holds a fail on
#                      testhost (run 0a1b, 09:00); origin's, fetched, holds platform-vm's pass (7c1e, 10:03), a pass
#                      after the fail: no check item. Each ref has a commit the other lacks: facts.unpushed, merge then push.
#   home/src/failing   a clone of daniel/failing. exports/1: gate and lint produce check/1. Its local note, never pushed
#                      (origin has no notes ref: facts.unpushed, push only), holds check-1/hosts.jsonl (platform-vm's
#                      pass, then mac's fail, a03f: check.failed, manual, run on mac) and lint's fail on testhost (0b2d:
#                      check.failed, `pot runs 0b2d`).
#   home/src/unrun     a clone of daniel/unrun. exports/1: gate (check/1), deploy (check/1, a required param without a
#                      default), "bad name" (check/1, a name that fails the pattern), review (review/1), status (none).
#                      Its note is on the tree of a commit HEAD merged with another branch: HEAD's tree differs, so
#                      gate is check.unrun (`pot dispatch --recipe gate --params {}`), "bad name" is check.unrun without
#                      a step, deploy and the rest are not. Its notes are pushed and fetched: nothing to push.
#   home/src/oddnotes  local only, no exports. refs/notes/facts/check-1 on HEAD's tree: lint's pass, a line that is not
#                      check/1 (pass with exit 1: partial), and a fail on testhost whose run id fails its pattern (ZZZZ:
#                      check.failed without a step); refs/notes/facts/review-1 (a contract grove does not know: listed,
#                      no items); refs/notes/facts/Odd (not NAME-MAJOR: unknown); refs/notes/facts/big-1 (a note over
#                      1 MiB: unknown).
if [ "$estate" = checks ]; then
  contracts="$(cd "$(dirname "$0")/.." && pwd)/contracts"
  # line EXPORT HOST RUN OUTCOME EXIT STARTED ENDED: one check/1 line.
  line() {
    printf '{"contract":"check/1","producer":{"tool":"pot","version":"0.15.0"},"export":"%s","kit":"self","params_digest":"sha256-RBNvo1WzZ4oRRq0W9+hknpT7T8If536DEMBg9hyq/4o=","host":"%s","run":"%s","outcome":"%s","exit":%s,"started_at":"%s","ended_at":"%s"}\n' \
      "$@"
  }
  # note DIR REF LINES-FILE [REV]: add LINES-FILE as the note on REV's tree (HEAD's by default) in REF.
  note() {
    g -C "$1" notes --ref "$2" add -F "$3" "$(g -C "$1" rev-parse "${4:-HEAD}^{tree}")"
  }
  # exports_doc EXPORT...: an exports/1 document (each export already rendered as JSON).
  exports_doc() {
    printf '{\n  "contract": "exports/1",\n  "producer": {"tool": "pot", "version": "0.15.0"},\n  "exports": [\n'
    local first=1 e
    for e in "$@"; do
      [ "$first" = 1 ] || printf ',\n'
      first=0
      printf '    %s' "$e"
    done
    printf '\n  ]\n}\n'
  }
  # export_json NAME PRODUCES [PARAMS]: one export (PRODUCES is JSON: "check/1" or null).
  export_json() {
    printf '{"name": "%s", "description": null, "kit": "self", "command": "check", "params": [%s], "produces": %s}' \
      "$1" "${3:-}" "$2"
  }
  required='{"name": "target", "type": "string", "description": null, "required": true, "default": null, "pattern": null, "options": null, "flag": "--target", "position": null}'
  # fetch_notes DIR: fetch origin's facts notes as grove sync does.
  fetch_notes() {
    g -C "$1" fetch -q origin '+refs/notes/facts/*:refs/notes/remotes/origin/facts/*'
  }
  lines="$root/lines"
  mkdir -p "$lines"

  # gated: a merge whose tree is the gated commit's; a fail here, a pass from elsewhere.
  remote gated
  clone gated
  gd="$src/gated"
  cp "$contracts/exports-1/gate.json" "$gd/exports.facts.json"
  g -C "$gd" add exports.facts.json
  g -C "$gd" commit -q -m "gated: exports"
  g -C "$gd" checkout -q -b feature
  commit "$gd" FEATURE "gated: feature"
  g -C "$gd" checkout -q main
  g -C "$gd" merge -q --no-ff -m "gated: merge feature" feature
  g -C "$gd" branch -q -D feature
  g -C "$gd" push -q origin main
  line gate platform-vm 7c1e pass 0 2026-12-24T10:02:11Z 2026-12-24T10:03:40Z >"$lines/gated-elsewhere"
  other="$root/other-gated"
  g clone -q "$remotes/gated.git" "$other"
  note "$other" refs/notes/facts/check-1 "$lines/gated-elsewhere" HEAD^2 # the merged branch's tip: the gated commit
  g -C "$other" push -q origin refs/notes/facts/check-1
  rm -rf "$other"
  fetch_notes "$gd"
  line gate testhost 0a1b fail 1 2026-12-24T08:58:00Z 2026-12-24T09:00:00Z >"$lines/gated-here"
  note "$gd" refs/notes/facts/check-1 "$lines/gated-here" HEAD^2

  # failing: two hosts' lines for gate (mac's fail is newest), lint failed here; never pushed.
  remote failing
  clone failing
  fl="$src/failing"
  exports_doc "$(export_json gate '"check/1"')" "$(export_json lint '"check/1"')" >"$fl/exports.facts.json"
  g -C "$fl" add exports.facts.json
  g -C "$fl" commit -q -m "failing: exports"
  g -C "$fl" push -q origin main
  { cat "$contracts/check-1/hosts.jsonl"; line lint testhost 0b2d fail 2 2026-12-24T12:00:00Z 2026-12-24T12:00:09Z; } \
    >"$lines/failing"
  note "$fl" refs/notes/facts/check-1 "$lines/failing"

  # unrun: the gated commit's tree is not HEAD's (a merge of a diverged branch).
  remote unrun
  clone unrun
  ur="$src/unrun"
  exports_doc "$(export_json gate '"check/1"')" "$(export_json deploy '"check/1"' "$required")" \
    "$(export_json "bad name" '"check/1"')" "$(export_json review '"review/1"')" "$(export_json status null)" \
    >"$ur/exports.facts.json"
  g -C "$ur" add exports.facts.json
  g -C "$ur" commit -q -m "unrun: exports"
  g -C "$ur" checkout -q -b feature
  commit "$ur" FEATURE "unrun: feature"
  line gate platform-vm 5d6e pass 0 2026-12-24T10:02:11Z 2026-12-24T10:03:40Z >"$lines/unrun"
  note "$ur" refs/notes/facts/check-1 "$lines/unrun"
  g -C "$ur" checkout -q main
  commit "$ur" README "unrun: on main"
  g -C "$ur" merge -q --no-ff -m "unrun: merge feature" feature
  g -C "$ur" branch -q -D feature
  g -C "$ur" push -q origin main refs/notes/facts/check-1
  fetch_notes "$ur"

  # oddnotes: what grove cannot read beside what it can.
  g init -q "$src/oddnotes"
  od="$src/oddnotes"
  commit "$od" README "oddnotes: initial"
  {
    line lint platform-vm 1a2b pass 0 2026-12-24T10:00:00Z 2026-12-24T10:01:00Z
    line gate platform-vm 3c4d pass 1 2026-12-24T10:00:00Z 2026-12-24T10:01:00Z
    line gate testhost ZZZZ fail 1 2026-12-24T11:00:00Z 2026-12-24T11:01:00Z
  } >"$lines/oddnotes"
  note "$od" refs/notes/facts/check-1 "$lines/oddnotes"
  printf '{"contract":"review/1","verdict":"ok"}\n' >"$lines/review"
  note "$od" refs/notes/facts/review-1 "$lines/review"
  note "$od" refs/notes/facts/Odd "$lines/review"
  { printf '{"contract":"big/1","pad":"'; head -c 1100000 /dev/zero | tr '\0' x; printf '"}\n'; } >"$lines/big"
  note "$od" refs/notes/facts/big-1 "$lines/big"
  exit 0
fi

[ "$estate" = estate ] || exit 0

# ---- The estate: providers with signed release tags, the repositories that pin them, and hosts. ----
#
#   home/src/kit     provider: signed v1.0.0, v1.1.0; v1.2.0 is an unsigned tag (not a release)
#   home/src/tool    provider: signed v0.1.0, v0.2.0
#   home/src/app     consumer (status/1): kit at v1.0.0, behind
#   home/src/site    consumer (status/1): kit at v1.1.0 through its mirror URL (an alias), plus a pattern whose
#                    provider grove has no checkout of
#   home/.workstation  consumer (flake.lock): tool at v0.1.0 (activated on testhost), then v0.2.0 (HEAD)
#   home/.config/grove/activated/.workstation   testhost activated the older commit
#   home/.local/state/grove/hosts/mac.json      a signed report: mac activated the older commit (owes a switch)
#   home/.local/state/grove/hosts/old-mac.json  a report with no signature
#   stubs/tuteur     prints stubs/status/NAME.json for `tuteur status -C .../NAME --json`, and
#                    stubs/release/NAME.json for `tuteur release verify -C .../NAME --json TAG` (release/1:
#                    kit's latest passes; tool's is unknown, with no signers file and an unreadable mirror)
#   stubs/pot        prints doctor/1's on.json for `pot doctor --json` (tests/contracts/doctor-1/), and
#                    stubs/runs.json (runs/1) for `pot runs --json`: a run in review, stops, a running run

keys="$root/keys"
mkdir -p "$keys"
ssh-keygen -q -t ed25519 -N '' -C fixture -f "$keys/release"
ssh-keygen -q -t ed25519 -N '' -C mac -f "$keys/mac"

# provider NAME TAG... : a remote with one commit per tag; a tag ending in `!` is left unsigned (lightweight).
provider() {
  local name=$1 seed="$root/seed-$1"
  shift
  g init -q "$seed"
  for tag in "$@"; do
    commit "$seed" CHANGES "$name ${tag%!}"
    if [ "${tag%!}" != "$tag" ]; then
      g -C "$seed" tag "${tag%!}"
    else
      g -C "$seed" -c gpg.format=ssh -c user.signingkey="$keys/release" tag -s -m "$name ${tag}" "$tag"
    fi
  done
  g init -q --bare "$remotes/$name.git"
  g -C "$seed" push -q --tags "$remotes/$name.git" main
  rm -rf "$seed"
  clone "$name"
}
provider kit v1.0.0 v1.1.0 'v1.2.0!'
provider tool v0.1.0 v0.2.0

rev() { g -C "$src/$1" rev-parse "$2^{commit}"; }
kit_v1_0=$(rev kit v1.0.0)
kit_v1_1=$(rev kit v1.1.0)
tool_v0_1=$(rev tool v0.1.0)
tool_v0_2=$(rev tool v0.2.0)

# consumer NAME: a local repository with a .gitmodules, which is what makes grove ask tuteur about it.
consumer() {
  g init -q "$src/$1"
  printf '[submodule "patterns/kit"]\n\tpath = patterns/kit\n\turl = %s\n' "$2" >"$src/$1/.gitmodules"
  g -C "$src/$1" add .gitmodules
  g -C "$src/$1" commit -q -m "$1: patterns"
}
consumer app "${forge}kit.git"
consumer site https://mirror.example.com/daniel/kit

# status/1 as tuteur would print it for each consumer.
mkdir -p "$root/stubs/status"
scion() { # NAME URL TAG COMMIT
  printf '{"name": "%s", "path": "patterns/%s", "url": "%s", "registered": true, "commit": "%s", "tag": "%s",
    "tag_from": "upstream", "filled": true, "clean": true, "latest": {"status": "current"}, "problems": []}' \
    "$1" "$1" "$2" "$4" "$3"
}
status() { # NAME SCIONS
  printf '{"version": 1, "repo": "%s", "scions_dir": "patterns",
  "graft": {"url": null, "commit": null, "tag": null, "latest": {"status": "untagged"}},
  "scions": [%s], "problems": []}\n' "$src/$1" "$2" >"$root/stubs/status/$1.json"
}
status app "$(scion kit "${forge}kit.git" v1.0.0 "$kit_v1_0")"
status site "$(scion kit https://mirror.example.com/daniel/kit v1.1.0 "$kit_v1_1"),
  $(scion lib https://github.com/someone/lib v3.0.0 0123456789abcdef0123456789abcdef01234567)"
# release/1 as `tuteur release verify -C DIR --json TAG` would print it for each provider's latest release.
mkdir -p "$root/stubs/release"
cat >"$root/stubs/release/kit.json" <<JSON
{"version": 1, "repo": "$src/kit", "tag": "v1.1.0", "object": null, "commit": "$kit_v1_1", "result": "pass",
 "signature": {"status": "pass", "reason": null, "signed": true, "principal": "fixture@person", "class": "person",
               "signers": "refs/heads/main:.forgejo/allowed_signers"},
 "branch": {"status": "pass", "reason": null, "name": "main", "ref": "refs/heads/main", "head": "$kit_v1_1"},
 "mirrors": {"status": "pass", "reason": null, "remotes": [{"name": "origin", "url": "${forge}kit.git",
             "object": null, "commit": "$kit_v1_1", "status": "pass", "reason": null}]},
 "nar_hash": {"status": "pass", "reason": null, "export": "sha256-x", "tree": "sha256-y"}}
JSON
cat >"$root/stubs/release/tool.json" <<JSON
{"version": 1, "repo": "$src/tool", "tag": "v0.2.0", "object": null, "commit": "$tool_v0_2", "result": "unknown",
 "signature": {"status": "unknown", "reason": "no signers file: no --signers, and no .forgejo/allowed_signers on the release branch",
               "signed": true, "principal": null, "class": null, "signers": null},
 "branch": {"status": "pass", "reason": null, "name": "main", "ref": "refs/heads/main", "head": "$tool_v0_2"},
 "mirrors": {"status": "unknown", "reason": "origin: git ls-remote failed", "remotes": [{"name": "origin",
             "url": "${forge}tool.git", "object": null, "commit": null, "status": "unknown", "reason": "git ls-remote failed"}]},
 "nar_hash": {"status": "unknown", "reason": "not computed", "export": null, "tree": null}}
JSON
cat >"$root/stubs/tuteur" <<SH
#!/bin/sh
# tuteur status -C DIR --json and tuteur release verify -C DIR --json TAG, from the fixture's files.
case "\$1 \$2" in
  "status -C") exec $(command -v cat) "$root/stubs/status/\${3##*/}.json" ;;
  "release verify") exec $(command -v cat) "$root/stubs/release/\${4##*/}.json" ;;
esac
exit 2
SH
chmod +x "$root/stubs/tuteur"
# pot's runs (runs/1) as `pot runs --json` would print them on testhost:
#   a1b2  review, in beta: 2 commits, 1 unsigned
#   c3d4  stopped for a grant, in alpha; e5f6, a newer stop in alpha, supersedes it (one item, not two)
#   0a0b  stopped in gamma, but granted since (no item)
#   1c1d  stopped in kit, then 2e2f exited there later (no item: the newest run of kit is not a stop)
#   3a3b  running in tool (no item)
run() { # ID STATE WORKSPACE STARTED ENDED [STOP] [CLONE] [ATTENTION]
  local ws=null
  [ -n "$3" ] && ws="{\"id\": \"repo:git.example.org/daniel/$3\", \"path\": \"$src/$3\", \"name\": \"$3\"}"
  printf '{"version": 1, "id": "%s", "state": "%s", "context": "work", "mode": "%s", "command": {"name": "agent",
   "kit": "root:agent@fixture", "instance": null, "typed": ["agent"]}, "argv": ["agent"], "workspace": [%s],
   "invoker": "person", "detached": false, "pane": null, "via": null, "parent": null, "started": "%s",
   "ended": %s, "exit": null, "lost": false, "stop": %s, "clone": %s, "attention": [%s], "children": []}' \
    "$1" "$2" "$( [ -n "${7:-}" ] && echo clone || echo in-place )" "$ws" "$4" "$5" "${6:-null}" "${7:-null}" "${8:-}"
}
stop() { # DIGEST FIX GRANTED_SINCE
  printf '{"reason": "grant", "kits": [{"id": "root:agent@fixture", "status": "ungranted", "digest": "%s",
   "source": null}], "fix": "%s", "grantedSince": %s}' "$1" "$2" "$3"
}
clone='{"base": "0123456789ab", "branch": "main", "commits": 2, "scionCommits": 0, "unsigned": 1,
  "refs": {"main": "ba9876543210"}, "uncommitted": 0, "nested": [], "fetchFailed": null, "size": 1048576,
  "fetched": null, "discarded": null, "keptUntil": null, "agentConfig": []}'
{
  printf '{"version": 1, "runs": [\n'
  run a1b2 review beta 2026-11-20T09:00:00 '"2026-11-20T09:30:00"' "" "$clone" '"1 unsigned"'; printf ',\n'
  run c3d4 stopped alpha 2026-11-18T08:00:00 '"2026-11-18T08:00:01"' "$(stop sha256:1111aaaa 'pot grant agent' false)"; printf ',\n'
  run e5f6 stopped alpha 2026-11-19T08:00:00 '"2026-11-19T08:00:01"' "$(stop sha256:2222bbbb 'pot grant agent' false)"; printf ',\n'
  run 0a0b stopped gamma 2026-11-19T10:00:00 '"2026-11-19T10:00:01"' "$(stop sha256:3333cccc 'pot grant agent' true)"; printf ',\n'
  run 1c1d stopped kit 2026-11-17T08:00:00 '"2026-11-17T08:00:01"' "$(stop sha256:4444dddd 'pot grant agent' false)"; printf ',\n'
  run 2e2f exited kit 2026-11-18T12:00:00 '"2026-11-18T12:05:00"'; printf ',\n'
  run 3a3b running tool 2026-11-21T07:00:00 null
  printf '\n]}\n'
} >"$root/stubs/runs.json"

# pot runs --json and pot doctor --json (doctor/1's on.json, pot's fixture copied into tests/contracts/). Flags may
# come before or after the subcommand, as pot's parser takes them; anything else is a usage error (exit 2), as
# pot's is. For `grove do`'s tests, `pot review ID --fetch` only says so, and `pot grant ...` says so and records
# it in stubs/granted (a test checks that grove never ran it without a person's y).
{
  printf '#!/bin/sh\ncat=%s\nruns=%s\ndoctor=%s\ngranted=%s\n' "$(command -v cat)" "$root/stubs/runs.json" \
    "$(cd "$(dirname "$0")/.." && pwd)/contracts/doctor-1/on.json" "$root/stubs/granted"
  cat <<'SH'
sub= json= fetch= rest=
for arg in "$@"; do
  case "$arg" in
    --json) json=1 ;;
    --fetch) fetch=1 ;;
    -*) echo "error: unexpected argument '$arg'" >&2; exit 2 ;;
    *) if [ -z "$sub" ]; then sub=$arg; else rest="$rest $arg"; fi ;;
  esac
done
case "$sub" in
  review) [ -n "$fetch" ] && { echo "pot (fixture): fetched run$rest"; exit 0; } ;;
  grant) echo "grant$rest" >>"$granted"; echo "pot (fixture): granted$rest"; exit 0 ;;
esac
[ -n "$json" ] || { echo "pot (fixture): only --json output is recorded" >&2; exit 2; }
case "$sub$rest" in
  runs) exec "$cat" "$runs" ;;
  doctor) exec "$cat" "$doctor" ;;
esac
echo "error: unrecognized subcommand '$sub$rest'" >&2
exit 2
SH
} >"$root/stubs/pot"
chmod +x "$root/stubs/pot"

# The config repository: grove.toml for the estate, the hosts' report signers, and two flake.lock commits.
g -C "$ws" checkout -q -- grove/grove.toml
sed 's|^scan = .*|scan = ["~/src/*", "~/src/worktrees/*/*", "~/.workstation"]|' "$ws/grove/grove.toml" >"$root/grove.toml"
mv "$root/grove.toml" "$ws/grove/grove.toml"
cat >>"$ws/grove/grove.toml" <<'TOML'

[hosts.testhost.after]
".workstation" = "home-manager switch --flake ~/.workstation"

[hosts.mac.after]
".workstation" = "sudo darwin-rebuild switch --flake ~/.workstation"

[aliases]
kit = ["https://mirror.example.com/daniel/kit"]

[release]
prepare = ["pot", "dispatch", "release-prepare", "--", "{repo}", "{version}"]
plans = "~/records/landing"
TOML
printf 'mac namespaces="grove-report" %s\n' "$(cat "$keys/mac.pub")" >"$ws/grove/allowed_signers"
lock() { # TOOL_TAG TOOL_REV
  cat >"$ws/flake.lock" <<JSON
{
  "nodes": {
    "nixpkgs": {
      "locked": { "owner": "NixOS", "repo": "nixpkgs", "rev": "d3b13ad75cc492690728f9307e443dec9ef9a20e", "type": "github" },
      "original": { "owner": "NixOS", "ref": "nixpkgs-unstable", "repo": "nixpkgs", "type": "github" }
    },
    "root": { "inputs": { "nixpkgs": "nixpkgs", "tool": "tool" } },
    "tool": {
      "locked": { "ref": "refs/tags/$1", "rev": "$2", "type": "git", "url": "${forge}tool.git" },
      "original": { "ref": "refs/tags/$1", "type": "git", "url": "${forge}tool.git" }
    }
  },
  "root": "root",
  "version": 7
}
JSON
  g -C "$ws" add -A
  g -C "$ws" commit -q -m "tool $1"
}
lock v0.1.0 "$tool_v0_1"
activated=$(g -C "$ws" rev-parse HEAD)
lock v0.2.0 "$tool_v0_2"

# testhost (where the tests run) activated the older commit: it owes a switch.
mkdir -p "$HOME/.config/grove/activated"
printf '%s\n' "$activated" >"$HOME/.config/grove/activated/.workstation"

# Reports from two Macs, as `grove here --report` writes them; mac's is signed, old-mac's is not.
hosts="$HOME/.local/state/grove/hosts"
mkdir -p "$hosts"
report() { # HOST COMMIT TAG REV [POT]
  printf '{
  "schema": "grove/1",
  "command": "here",
  "host": "%s",
  "observed_at": "2026-11-01T12:00:00Z",%s
  "configs": [
    {
      "repo": ".workstation",
      "activated": "%s",
      "pins": [
        { "via": "flake input tool", "url": "%stool.git", "tag": "%s", "commit": "%s" }
      ]
    }
  ]
}\n' "$1" "${5:-}" "$2" "$forge" "$3" "$4" >"$hosts/$1.json"
}
# mac's report carries its pot (doctor/1's facts, from grove 0.3.0), with one row pot doctor marks (grove 0.4.0
# reports carry them); old-mac's is older and has none.
mac_pot='
  "pot": {
    "version": "0.6.0",
    "root": { "name": "home-manager", "manifest": "/nix/store/0000000000000000000000000000000-pot-root-home-manager.json" },
    "active": true,
    "ok": false,
    "runs_under": "bubblewrap",
    "backends": [ { "name": "seatbelt", "works": true, "selected": true } ],
    "marks": [
      { "check": "bindings/credential/api.example", "text": "credential api.example: file /Users/u/token (present, 0644: others can read it; chmod 600 it)",
        "fix": "chmod 600 /Users/u/token" }
    ],
    "source": "pot doctor --json",
    "observed_at": "2026-11-01T12:00:00Z"
  },'
report mac "$activated" v0.1.0 "$tool_v0_1" "$mac_pot"
ssh-keygen -q -Y sign -n grove-report -f "$keys/mac" "$hosts/mac.json"
report old-mac "$activated" v0.1.0 "$tool_v0_1"

# ---- Landing plans (landing-plan/1, asst's) in ~/records, and the person's signing key. ----
#
#   ~/records/landing/2026-11/2026-11-30-tool-0.3.0.md   unsigned, not expired: plan.sign
#   ~/records/landing/2026-11/2026-11-29-site-1.0.1.md    signed, its outcome stopped at the tag: plan.land
#   ~/records/landing/2026-11/2026-11-20-app.md          signed, every entry landed: no item
#   ~/records/landing/2026-11/2026-11-01-alpha.md        expired, never signed: plan.land, manual
#   ~/records/landing/index.md                           not a plan (no toml block)
#   ~/.gitconfig     user.signingkey = ~/keys/person.pub, gpg.format = ssh (the tests point GIT_CONFIG_GLOBAL here)
#   ~/keys/person    a throwaway key, made on each run, that signs the fixture's signed plans
mkdir -p "$HOME/keys"
ssh-keygen -q -t ed25519 -N '' -C person -f "$HOME/keys/person"
printf '[gpg]\n\tformat = ssh\n[user]\n\tsigningkey = %s\n' "$HOME/keys/person.pub" >"$HOME/.gitconfig"
recs="$HOME/records"
landing="$recs/landing/2026-11"
g init -q "$recs"
mkdir -p "$landing"
printf -- '---\ntype: Index\n---\n\n# Landing plans\n' >"$recs/landing/index.md"
sha() { printf '%040d' 0 | tr 0 "$1"; }
landing_plan() { # ID CREATED EXPIRES REPO
  cat >"$landing/$1.md" <<PLAN
---
type: Landing plan
title: "$1"
---

\`\`\`toml
plan = 1
id = "$1"
created = $2
expires = $3
prepared_by = { principal = "agent@platform-vm" }

[[entry]]
kind = "merge"
repo = "$4"
pr = 3
head = { ref = "agent/release", sha = "$(sha a)" }
base = { ref = "main", sha = "$(sha b)" }
check = "release"
diff = { files = 2, insertions = 10, deletions = 1 }

[[entry]]
kind = "tag"
repo = "$4"
tag = "v9.9.9"
sha = "$(sha a)"
message = "v9.9.9"
changelog = "sha256:$(printf '%064d' 0 | tr 0 c)"
\`\`\`
PLAN
}
outcome() { # ID ACTION1 ACTION2 STOPPED
  local digest
  digest=$(sha256sum "$landing/$1.md" | cut -d' ' -f1)
  cat >"$landing/$1.outcome.json" <<JSON
{"outcome": 1, "written": "2026-11-29T12:00:00+00:00", "path": "$1.md", "dry_run": false,
 "digest": "sha256:$digest", "id": "$1", "signer": "daniel@person", "reasons": [],
 "entries": [{"index": 1, "kind": "merge", "action": "$2"}, {"index": 2, "kind": "tag", "action": "$3"}],
 "expects": [], "stopped": $4}
JSON
}
landing_plan 2026-11-30-tool-0.3.0 2026-11-30T09:00:00Z 2099-01-01T00:00:00Z git.example.org/daniel/tool
landing_plan 2026-11-29-site-1.0.1 2026-11-29T09:00:00-06:00 2099-01-01T00:00:00Z git.example.org/daniel/site
landing_plan 2026-11-20-app 2026-11-20T09:00:00Z 2099-01-01T00:00:00Z git.example.org/daniel/app
landing_plan 2026-11-01-alpha 2026-11-01T09:00:00Z 2026-11-02T09:00:00Z git.example.org/daniel/alpha
for id in 2026-11-29-site-1.0.1 2026-11-20-app; do
  ssh-keygen -q -Y sign -n landing-plan -f "$HOME/keys/person" "$landing/$id.md"
done
outcome 2026-11-29-site-1.0.1 merged needs-daniel '"entry 2 is a tag for the person key"'
outcome 2026-11-20-app done tagged null
g -C "$recs" add -A
g -C "$recs" commit -q -m "landing plans"
