## Project context

- **Domain terms & ADRs**: Read `GLOSSARY.md` and `docs/adr/` before designing interfaces, writing tests, or naming symbols.
- **Dictionary translation & maintenance**: Whenever creating, editing, or auditing any **Host Dictionary** (`dicts/host.toml`) or **Agent Dictionary** (`dicts/<agent>.toml`), load and follow `.agents/skills/translate-dict/SKILL.md` in full before writing entries.
- **Dictionary static gate**: Validate any dictionary change with `python3 scripts/check_dicts.py <path-or-dir>` (defaults to `dicts/`).

## Agent skills

### Issue tracker

Local markdown files under `scratch/<feature-slug>/`. See `docs/agents/issue-tracker.md`.

### Triage labels

Default five canonical triage roles (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context (`GLOSSARY.md` and `docs/adr/` at the repo root). See `docs/agents/domain.md`.
