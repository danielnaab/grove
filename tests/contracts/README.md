---
status: current
sources:
  - tuteur repository, tag v0.1.0, commit e8236dd2e40b5517a21824dceb31dc37588f507a (status/1)
  - graft repository, branch contracts, commit 99028f7caa789acaeee280c3fd44d4382b0e5073 (runs/1, first copy)
  - pot repository, main, commit 1db155dcc0213eaa9e00d53cc5b8ba10a8214103 (runs/1, checked unchanged 2026-11-22)
  - pot repository, tag v0.17.0, commit 24292047419b1036518ae7f1aec44bf7a0b402ea (runs/2, 2026-12-27; first copied from PR #23, commit 1ab4ffd, 2026-12-07)
  - pot repository, main, commit 1ad1e99 (doctor/1, pot 0.7.0, 2026-11-28)
  - tuteur repository, main, commit 9122bf4 (release/1, tuteur 0.3.1, 2026-11-28)
  - tuteur repository, PR #10, branch agent/release-check, commit c6b29bf (release-check/1, unreleased, 2026-12-02)
  - homelab repository, PR #119, branch agent/pot-runner-grant, commit 9864601 (pot-runner-status/1, unmerged, 2026-12-10)
  - assistant repository, main, commit 36c4baf (landing-plan/1 and the lander's outcome file: asst's packages/asst/src/asst/domain/landing.py, services/landing.py, tests/unit/test_landing_plan.py; no schema exists, 2026-12-01)
  - notebook-kit repository, branch agent/tasks-1-contract, commit 8017758 (tasks/1, unreleased draft, 2026-12-23)
  - pot repository, tag v0.15.0, commit b531894 (check/1 and exports/1; the copies from 22e07a7, checked byte-identical 2026-12-24)
---

# Contract fixtures grove reads

Copied from the repositories that own each contract, unchanged except for names: grove is public, so a
private workspace and instance name in pot's `runs/1` and `doctor/1` fixtures are replaced by neutral ones
(`notes`, `work`), consistently in every file. grove's readers in `src/sources/` are tested
against them. Copy them again when a contract changes, and note the new commit here.

| here | there |
|---|---|
| `status-1.schema.json`, `status-1/` | tuteur v0.1.0: `contracts/status-1.schema.json`, `contracts/fixtures/status-1/` (`tuteur status --json`) |
| `runs-1.schema.json`, `runs-1.event.schema.json`, `runs-1/` | pot: `contracts/runs-1*.schema.json`, `contracts/fixtures/runs-1/` (`pot runs --json`) |
| `runs-2.schema.json`, `runs-2.event.schema.json`, `runs-2/` | pot v0.17.0 (`2429204`): `contracts/runs-2*.schema.json`, `contracts/fixtures/runs-2/`, all of it, `inside-run.record.json` included (`pot runs --json`; the `signed` list since 0.17.0). No names replaced: pot's files already use neutral ones |
| `doctor-1.schema.json`, `doctor-1/` | pot 0.7.0: `contracts/doctor-1.schema.json`, `contracts/fixtures/doctor-1/` (`on.json`, `off.json`; `pot doctor --json`) |
| `release-1.schema.json`, `release-1/` | tuteur 0.3.1: `contracts/release-1.schema.json`, `contracts/fixtures/release-1/` (`tuteur release verify --json`) |
| `release-check-1.schema.json`, `release-check-1/` | tuteur c6b29bf (PR #10, not yet released): `contracts/release-check-1.schema.json`, `contracts/fixtures/release-check-1/` (`ready.json`, `not-ready.json`, `unknown.json`; `tuteur release check --json`) |
| `pot-runner-status-1.schema.json`, `pot-runner-status-1/` | homelab 9864601 (PR #119, not yet merged): `docs/contracts/pot-runner-status-1.schema.json`, `docs/contracts/fixtures/pot-runner-status-1/` (the status file `pot-runner-status.service` writes). Names replaced: `flexion-assistant` by `meetings`, `192.168.1.51` by `10.0.0.5`, `claude-code@flexion` by `claude-code@work` |
| `tasks-1.schema.json`, `tasks-1/` | notebook-kit 8017758 (branch agent/tasks-1-contract, not yet released): `contracts/tasks-1.schema.json`, `contracts/fixtures/tasks-1/` (`active.json`, `empty.json`, `skipped.json`; the committed `tasks.facts.json`) |
| `check-1.schema.json`, `check-1/` | pot v0.15.0: `contracts/check-1.schema.json`, `contracts/fixtures/check-1/` (`pass.jsonl`, `hosts.jsonl`, `params.jsonl`: notes, one line per run; `invalid/`) |
| `exports-1.schema.json`, `exports-1/` | pot v0.15.0: `contracts/exports-1.schema.json`, `contracts/fixtures/exports-1/` (`gate.json`, `none.json`: the committed `exports.facts.json`; `invalid/`) |
| `landing-plan-1/` | assistant 36c4baf: no schema or golden files exist there. `2026-11-29-tool-0.7.0.md` is asst's unit-test plan (`tests/unit/test_landing_plan.py`, `PLAN`) with neutral names; `2026-11-29-tool-0.7.0.outcome.json` is shaped as `services/landing.py`'s `write_outcome` writes it (`outcome: 1` and `PlanReport`), stopped at a tag |

They were first copied from graft's `contracts` branch (commit `99028f7`). On 2026-11-22 tuteur v0.1.0's
`status/1` files and pot's `runs/1` files were byte-identical to those copies, so only the provenance changed.
tuteur keeps graft's field names in `status/1` (`scions` are its patterns, `graft` is its own pin), and produces
it from 0.1.0 (graft from v2.22.0), so grove reads either tool's output with one parser.

The prose of each contract is in its owner's repository: tuteur's `contracts/status-1.md` and pot's
`contracts/runs-1.md`; homelab's `docs/contracts/pot-runner-status-1.md`; notebook-kit's `contracts/tasks-1.md`; pot's `contracts/check-1.md` and `contracts/exports-1.md`. grove reads leniently: it ignores fields it does not know and treats values it does not
know as ones it does not act on.
