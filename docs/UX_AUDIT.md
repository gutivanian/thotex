# ThoTeX UX audit — mobile first (2026-10-22)

Expert evaluation of the live dev site (https://thotex.gutivanian.id) with the
six audit skills in `.claude/skills/`: UX audit & rethink (IxDF), Nielsen's
10 heuristics, WCAG 2.2 AA, Don Norman's 7 principles, cognitive walkthrough
and UI design review. It is a simulated expert review: validate the open
items with real users.

## Scope and evidence

- **Screens**: landing (new), sign-in / register, projects dashboard (empty
  and filled), editor (files, editor and PDF views), menus and dialogs.
- **Viewports**: 320×640 and 390×844 (phones, the primary target) and
  1440×900 (desktop), Chromium via Playwright.
- **Automated**: axe-core 4.10 on every screen; horizontal-overflow and
  target-size probes. Existing QA suites (`thotex-qa`, 822 cases) cover
  keyboard paths, dialogs and responsive behaviour.
- **Personas**: *Rina*, a master's student writing her thesis on her phone
  between classes (novice LaTeX user); *Dr. Adi*, a supervisor reviewing on a
  laptop (expert, occasional).

## Scores

| Framework | Before | After fixes | Notes |
|---|---|---|---|
| IxDF UX health (85) | 56 — C | 68 — B | Findable and Usable on phones were the weak factors |
| Nielsen (issues sev ≥3) | 5 | 0 | 4 open issues of severity ≤2 |
| WCAG 2.2 AA (axe) | 1 moderate, 1 minor | 0 | Manual items below |
| Don Norman (principles well met) | 4 / 7 | 6 / 7 | Conceptual model of "Go live" still weak |
| Cognitive walkthrough (first task) | ~45 % success | ~80 % | "Sign up → write → compile → share" on a phone |
| UI design review | 7.4 / 10 | 8.0 / 10 | Consistent tokens; landing page added |

## Findings

Severity: 4 catastrophic · 3 major · 2 minor · 1 cosmetic.

| # | Finding | Framework | Sev | Status |
|---|---|---|---|---|
| 1 | No landing page: `/` jumped to the sign-in form, nothing explained the product | IxDF Findable/Credible, Walkthrough step 1 | 3 | **Fixed** — landing page, "Start writing" opens the register form |
| 2 | Editor on phones had no menubar and no rail: no File menu (export, history, settings…), no Review, Chat, AI or history panels, no command palette | Nielsen H6/H7, Norman Discoverability, IxDF Findable | 4 | **Fixed** — Menu button with essentials, every panel and "All commands" |
| 3 | Editor toolbar 462 px wide on a 390 px phone: Editing/Suggesting and Find were off-screen | WCAG 1.4.10 Reflow, Norman Discoverability | 3 | **Fixed** — Source/Visual moves into More on phones |
| 4 | Dashboard on phones hid Archived, Trash and Tags (sidebar only) | Nielsen H3/H6, IxDF Findable | 3 | **Fixed** — list chips under the search field |
| 5 | Dashboard heading stayed "All projects" in Archived / Trash / tag views | Nielsen H1, Norman Feedback | 2 | **Fixed** — heading names the list |
| 6 | Phone side tab said "Files" while showing Review, Chat… | Norman Mapping, Nielsen H4 | 2 | **Fixed** — tab shows the open panel; tap again for files |
| 7 | Split-view "Layout" menu shown on phones where it does nothing | Nielsen H8, Norman Constraints | 1 | **Fixed** — hidden on phones |
| 8 | Editor had no `main` landmark (axe landmark-one-main) | WCAG 1.3.1 / 2.4.1 | 2 | **Fixed** |
| 9 | Sort headers were `<button role="columnheader">` (axe aria-allowed-role) | WCAG 4.1.2 | 1 | **Fixed** — role on a wrapper, real buttons inside |
| 10 | Stop pressed while a compile was starting did nothing (found in QA) | Nielsen H3, Norman Feedback | 3 | **Fixed** earlier (1f33e6f, 5282943) |
| 11 | Narrow editor shows the Editing/Suggesting switch as an icon only | Norman Signifiers, Nielsen H6 | 2 | Open — consider a two-state pill ("Edit / Suggest") instead of a single icon |
| 12 | "Go live" is not self-explanatory for novices (what is live vs. saved?) | Norman Conceptual model, Nielsen H2 | 2 | Open — go live automatically when a collaborator joins, or rename to "Live editing" with a one-line explanation on first use |
| 13 | Dashboard rows on phones squeeze title, date and actions on one line | UI review Layout, IxDF Small screens | 1 | Open — two-line rows (title / date) on phones |
| 14 | First list load shows a skeleton for 3+ s on the dev server | Nielsen H1 | 2 | Open (infrastructure: API latency 1.5–3.5 s on the dev VM) |

### What already works well

- Design tokens (OKLCH palette, type scale, radii) used consistently; light
  and dark themes; contrast notes in `app.css` (≥ 4.5:1 for muted text).
- Inputs switch to 16 px on phones (no iOS focus zoom); 44 px mobile tabs
  with `env(safe-area-inset-bottom)`.
- Dialogs trap focus, close on Escape (also when focus fell back to the
  page) and restore focus; menus are keyboard operable.
- Clear system status in the editor: save state, compile button states,
  structured logs with "Go to" line links, toasts.
- No horizontal scroll at 320 px on landing, sign-in, dashboard and editor.

## Cognitive walkthrough — "Rina writes her first document on her phone"

| Step | Q1 goal | Q2 visible | Q3 understood | Q4 feedback | Note |
|---|---|---|---|---|---|
| Open the site | ✅ | ✅ | ✅ | ✅ | Landing page explains the product (was ❌) |
| Create an account | ✅ | ✅ | ✅ | ✅ | "Start writing" lands on Register |
| Create a project | ✅ | ✅ "New" | ✅ templates | ✅ opens editor | |
| Type and compile | ✅ | ⚠️ compile is in the PDF tab or Menu | ✅ | ✅ PDF + log | Was ❌ in the editor view before the Menu |
| Share with a supervisor | ✅ | ✅ Share icon | ⚠️ icon only on phones | ✅ dialog | Label hidden below 900 px |
| Read the supervisor's comments | ✅ | ✅ Menu → Review | ✅ | ✅ | Was ❌: no way to open Review on a phone |

## Recommendations (next)

1. Two-state Edit/Suggest control and an explicit "Live editing" model
   (findings 11, 12) — validate with 3–5 novice users.
2. Two-line project rows on phones (13).
3. Usability test the phone flow above with real students; track task
   success and time on task.
4. Manual screen-reader pass (NVDA / VoiceOver) of the editor and PDF view;
   automated checks cover only part of WCAG.
