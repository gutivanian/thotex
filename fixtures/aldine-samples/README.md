# Aldine Sample Documents

**Source:** https://github.com/trahloff/Aldine
**License:** AGPL-3.0

## Purpose

These are SAMPLE DOCUMENTS ONLY, used as test fixtures for ThoTeX compiler
(XeLaTeX) testing — minimal compile checks, multi-file projects, bibliography,
and font-related edge cases.

## License constraint

- The files in this directory are LaTeX source documents (`.tex` only),
  taken from the Aldine repository's template and e2e-fixture directories.
- They are used under the terms of the AGPL-3.0 license of the Aldine
  repository.
- **No Aldine code was copied.** No JavaScript/TypeScript/Svelte/Rust/Python/shell
  files, no application logic, no UI components, and no build scripts from
  Aldine are present in this directory or anywhere in the ThoTeX repository.
- **ThoTeX's UI/UX must differ from Aldine's.** Aldine's design and interface
  are not to be replicated; only its sample documents are used as compile
  inputs.

## Files

- `templates/article/main.tex` — minimal article template
- `templates/beamer/main.tex` — beamer presentation template
- `templates/iac-paper/main.tex` — conference paper template
- `templates/report/main.tex` + `templates/report/chapters/introduction.tex` — multi-file report
- `e2e/fixtures/demo-paper/main.tex` — demo paper fixture
- `e2e/fixtures/import-latexmkrc/main.tex` — latexmkrc import fixture
- `e2e/fixtures/import-xepersian/main.tex` — xepersian (RTL) import fixture

Retrieved 2026-10-16 via shallow clone of the Aldine repository at HEAD.
Only `.tex` files were copied; the clone was discarded afterward.
