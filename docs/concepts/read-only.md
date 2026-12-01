---
status: current
sources:
  - grove design record, "Read only" (quoted in the G0 brief, 2026-11-21)
  - "G2 decisions (Daniel, 2026-12-01): docs/concepts/inbox.md (grove#4) decisions 1, 2 and 4-6; docs/concepts/forge.md (grove#5) decisions 1-3"
---

# Read only

grove observes. Reading never changes HEAD, a branch, the index or the working tree of any repository it shows
(design record, "Read only"). This is what makes it safe to run anywhere, at any time, by a person or an agent.

From G2, grove can also act, in exactly one way: `grove do` (and the dashboard's run key, which calls it) runs an
item's printed `next` command as the person at the terminal, after showing it. Everything else stays read only.

What that means in practice:

- **`grove sync` only fetches.** `git fetch` updates remote-tracking refs (`origin/main`) and `FETCH_HEAD`.
  It never touches your branches or files. grove's own code never merges, rebases or pulls. You do that when you
  choose to, or you ask `grove do` to run the command an item printed.
- **Reading does not write either.** A plain `git status` refreshes the index and briefly takes `index.lock`,
  which can collide with an editor or another git command. grove runs it with `--no-optional-locks`.
- **A person starts every action.** `grove do` shows host, class, argv and working directory before anything runs.
  `read` and `local` steps run on one key (or, without a terminal, only with `--execute`); `push`, `sign`, `merge`
  and `host` steps need a fresh `y` at a terminal and otherwise exit 10. Items for another host are shown, never
  run. Each step is appended to `actions.jsonl` in grove's state directory; its output is not kept.
- **Production repositories are observed only.** If `grove.toml` lists a repository under this host's
  `production`, grove shows it but never fetches it, and `grove do` never runs a step that changes it.
- **No stored secrets.** grove holds no keys, tokens or push rights, and writes none to `grove.toml`, its state, its
  cache or its log. Fetches use whatever your git already uses, with prompts turned off
  (`GIT_TERMINAL_PROMPT=0`), so a fetch that needs a password fails instead of hanging. Forge reads use a
  credential command you name (`[forges.NAME] credential`, such as `gh auth token`): its output is held in memory
  for one refresh, sent only to that forge's API, and never printed or stored. Signing runs `ssh-keygen` with your
  key's path; grove never reads the key. `grove config check` rejects anything in `grove.toml` that looks like a
  secret.
- **On the host, not inside a pot run.** When `POT_POLICY` is set, `grove do` refuses and grove makes no forge
  reads.
- **Config from the committed tree.** grove reads `grove.toml` at `HEAD` of `~/.workstation`, never the working
  tree, so what grove does is always something you committed.

Machine state (the last sync outcome, and from G2 hidden items, the forge cache and the action log) lives in
`~/.local/state/grove/` and is safe to delete; the action log is the only record of what `grove do` ran.
