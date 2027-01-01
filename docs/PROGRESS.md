# Progress log

Running log of what was done, what is tested and what is left. Newest entries at the bottom
of each milestone section. See `docs/TASKS-M0.md` for the checklist.

## M0 — Foundation

### 2026-10-30 — Task 1: Repo
- Done: README (editions, status pre-alpha), CONTRIBUTING stub, `.gitignore`, `.editorconfig`,
  Cargo workspace (`crates/core`, `crates/db`, `crates/api`, `crates/demo-data`,
  `apps/desktop/src-tauri`), pnpm workspace (`apps/*`), `docs/spec.md` v0.1, ADR folder.
- Tested: `cargo check --workspace` passes with stub crates; pnpm workspace resolves.
- Left: everything else in M0.

### 2026-10-30 — Task 2: App skeleton
- Done: `apps/desktop` Tauri 2 shell (`src-tauri`, icons generated from `assets`-free source
  via `tauri icon`), React 19 + TypeScript (strict) + Vite 7 + Tailwind 3.4. Scripts: `lint`
  (eslint 9 flat config, react-hooks, typescript-eslint), `format`/`format:check` (prettier +
  tailwind plugin), `typecheck` (`tsc -b`), `test` (vitest + Testing Library, jsdom). Rust:
  `rustfmt.toml`, clippy with `-D warnings` clean.
- Tested: `pnpm typecheck`, `pnpm lint`, `pnpm format:check`, `pnpm test`, `pnpm build`,
  `cargo build -p madrasa-desktop`, `pnpm tauri build --debug --no-bundle`; the debug binary
  launches under Xvfb and runs until killed (only harmless libEGL warnings).
- Left: in-process API start-up in the shell (task 5), bundling targets in CI (task 10).

### 2026-10-30 — Task 3: Design system
- Done: tokens in `src/styles/tokens.css` (light, dark, print-forces-light) exposed through
  `tailwind.config.ts`; `ThemeProvider` (system / light / dark, persisted). Inter and Noto
  Nastaliq Urdu bundled via `@fontsource` (woff2 shipped in `dist`, no network). Components in
  `src/components/ui`: Button, Input, Select, Table (sort, filter, paginate), Card, Badge,
  Dialog (focus trap, Escape, restore focus), Toast (provider + `useToast`, aria-live),
  EmptyState, Spinner, Breadcrumbs. i18n layer `src/i18n` with `en` and `ur` dictionaries,
  `t()` with placeholders, `Intl` number/date formatting, `<html lang dir>` switching.
- Tested: 28 vitest tests: dictionary parity (every key, same placeholders), provider
  behaviour, every component, and an RTL suite that renders all components under Urdu and
  asserts `dir="rtl"`, translated chrome and no physical left/right utilities.
- Left: nothing for M0.

### 2026-10-30 — Task 4: App shell
- Done: `AppShell` (skip link, collapsible sidebar, top bar, main region), `Sidebar` driven by
  `src/app/navigation.ts` and edition flags (`FeaturesProvider` reads `/system/features`,
  Lite defaults until the API answers), `TopBar` with Ctrl+K search stub, notifications stub,
  help dialog, user menu (language, theme, logout). `SessionProvider` (token in localStorage,
  `/auth/me` on start), `RequireAuth`, `SetupGate` (routes to `/setup` when the API says
  setup is needed), `Dashboard` with four placeholder cards and an empty activity list,
  `ComingSoon` page for every unfinished module, `Login` page. Typed API client in `src/api`.
- Tested: 8 shell tests (edition-based visibility for Lite vs Nexus, dashboard placeholders,
  Coming soon navigation, Ctrl+K, language switch + logout, collapse + keyboard order,
  anonymous redirect). Playwright screenshots of the built UI at 1366×768 and 1920×1080 in
  en/ur × light/dark: no console errors, no horizontal scroll, RTL mirrored correctly.
- Left: real setup wizard page (task 8); login against the real API (task 6).

### 2026-10-30 — Tasks 5–7: Backend, database, auth, edition flags (one commit; the crates
depend on each other and were built together)
- Done, `crates/core` (pure): `edition` (Edition/Feature flags, soft limits), `permissions`
  (20 permission codes, built-in roles with default grants, `PermissionSet`), `hlc` (hybrid
  logical clock stamps), `ids` (UUID v7), `password` (Argon2id, lockout policy 5 tries/15 min),
  `session_token` (random token, SHA-256 stored), `backup` (DEK wrapped by Argon2id-derived keys
  from the backup password and a Crockford-base32 recovery key, AES-256-GCM).
- Done, `crates/db`: migration `0001_foundation.sql` (schools, users, roles, permissions,
  user_roles, sessions, settings, audit_log, custom_field_definitions; UUID v7 keys,
  `school_id`, sync columns, soft delete, JSONB custom, append-only triggers on audit_log),
  repositories that write the audit log in the same transaction, `testing::TestDb` (throwaway
  database per test, skipped when `MADRASA_TEST_DATABASE_URL` is unset).
- Done, `crates/api`: Axum router under `/api/v1`: `/health`, `/system/features`,
  `/setup/status`, `/setup`, `/auth/login|logout|me`, `/users` (admin), `/schools/current`,
  `/audit`, `/nexus/status` (feature-gated stub). `CurrentUser` extractor loads the session and
  effective permissions; handlers call `require(permission)`; `AppState::require_feature`.
  Bootstrap: external `MADRASA_DATABASE_URL` or bundled PostgreSQL (feature
  `embedded-postgres`, ADR 0001). `madrasa-server` binary for Standard/dev.
- Done, desktop shell: starts database + API on a background runtime, exposes `api_base_url`
  command, stops both when the window closes.
- Tested: core 27 unit tests; db 9 integration tests (schema rules for every table, append-only
  audit log, create/update/delete audited with old/new values and no secrets, unique school
  codes, settings upsert + redaction, default roles, sessions, lockout counters); api 6
  end-to-end tests (health, setup once + validation + key material, login/me/logout, lockout
  after 5 failures incl. audit, teacher 403 on `/users` and `/audit` while admin 200, inactive
  account refused and existing session dies, edition flags: `/nexus/status` 403
  `feature_unavailable` in Lite, 403 `forbidden` without `nexus.admin` after switching to
  Nexus, 200 once granted). `madrasa-server` built with `embedded-postgres` started bundled
  PostgreSQL 16.15.1 from scratch, migrated, answered `/health`, completed `/setup` and
  `/auth/login` (run as a non-root user; PostgreSQL refuses to run as root).
- Notes: the bundled archive is downloaded by the `postgresql_embedded` build script from
  GitHub releases (cached under `~/.theseus/postgresql`); this sandbox's proxy blocks the GitHub
  API, so the archive was pre-seeded into the cache by direct download. CI has normal access.
- Left: Windows run of the bundled database (CI build only, not executed here).

### 2026-10-30 — Task 8: First-run setup wizard
- Done: `POST /setup` (one transaction: school, default roles + grants, admin user with
  principal + admin roles, settings incl. academic year month, currency PKR, wrapped backup
  keys, setup marker; returns the recovery key once). UI wizard `src/pages/Setup.tsx`: steps
  School → Academic year → Administrator → Backup security (+ summary) → Recovery key (print
  button with print-only stylesheet, acknowledgement checkbox, go to login). `SetupGate` routes
  to `/setup` while setup is needed.
- Tested: api `setup_runs_once_and_validates_input`; vitest: step validation, request mapping,
  full wizard walk-through with mocked API (validation messages, recovery key shown, ack gate,
  navigation to login), server-side error surfaced.
- Left: nothing for M0.

### 2026-10-30 — Task 9: Demo data
- Done: `crates/demo-data`: deterministic generator (seeded) for "DEMO Gulshan Model School"
  (code `DEMO01`, `is_demo = true`): 1,200 students across KG–12 × sections A/B/C (39
  classes, 30–31 each, plausible ages, unique `DEMO-nnnnn` admission numbers), 120 staff
  (1 principal, 2 admins, 2 accountants, 115 teachers with subjects, usernames `demo.*`).
  Loader inserts the school, default roles and staff accounts (shared documented password)
  in one transaction and marks setup complete; students and classes are written as JSON
  until their tables arrive in M1. CLI `madrasa-demo generate --out <dir>` /
  `madrasa-demo load --yes [--out <dir>]`.
- Safety: the loader errors without `confirmed`/`--yes`, when a non-demo school exists, and
  when demo data is already present. Nothing calls it from the app.
- Tested: 3 generator unit tests (determinism, sizes/classes/roles, DEMO marking and
  uniqueness), 2 loader integration tests (loads into an empty DB and verifies accounts,
  refuses with a real school present and inserts nothing). CLI run manually against a
  scratch database: refused without `--yes`, loaded 120 accounts with it.
- Left: persisting students/classes once M1 adds their tables.

### 2026-10-30 — Task 10: CI and packaging
- Done: `.github/workflows/ci.yml` (frontend lint/format/types/tests/build; Rust fmt, clippy
  incl. the `embedded-postgres` feature, tests with a PostgreSQL 16 service on Linux and
  skipped DB tests on Windows; desktop bundles `deb,appimage` on Linux and `nsis` on Windows
  uploaded as artifacts) and `release.yml` (tag `v*` → draft pre-release with unsigned
  installers via `tauri-apps/tauri-action`). Bundled-PostgreSQL archive cached in CI.
- Tested locally (Linux): `pnpm tauri build --bundles deb,appimage` produced
  `Madrasa_0.1.0_amd64.deb` (45 MiB, depends on libwebkit2gtk-4.1-0 and libgtk-3-0) and
  `Madrasa_0.1.0_amd64.AppImage` (120 MiB); the `.deb` installs with `dpkg -i` (binary,
  desktop entry, icons). Full flow driven with xdotool under Xvfb on a fresh data directory:
  bundled PostgreSQL starts → setup wizard (5 steps) → recovery key page → login → themed
  dashboard. Screenshots reviewed at 1366×768.
- Verified in CI after the push: all jobs green on Linux and Windows, NSIS installer
  artifact produced. The release workflow (tag `v*`) has not been exercised yet.

### M0 status
- Linux: "fresh install → setup wizard → login → themed dashboard" works in the packaged app;
  all tests pass (core 27, db 9, api 6, demo-data 5, vitest 45); fmt, clippy, eslint,
  prettier and tsc are clean.
- Windows: CI run 41022747057 passed: fmt, clippy, unit tests, the bundled-PostgreSQL server
  build and the NSIS desktop installer all succeed on windows-latest. Together with the Linux
  verification this meets M0's "both Linux and Windows CI builds" condition. (The installed
  Windows app has not been exercised by hand; that is the first thing to do on a Windows PC.)
- Fixes found during verification: the setup gate used to redirect to login before the
  recovery key could be read (fixed and tested); the embedded database start now stops a
  stale or orphaned server first; `madrasa-server` handles SIGTERM so the bundled database
  shuts down cleanly.

## M1 — Lite core

### 2026-10-30 — Stage 1: Academic structure, students and guardians (branch `m1-stage-1-academic-students`)
- Done, `crates/core`: `students` module (student number format `<prefix>-<year>-<5 digits>`,
  CNIC/B-Form and phone normalisation, duplicate rules, status/relationship enums); new
  permissions `academics.read` / `academics.manage` with role defaults (teachers also get
  `teachers.read`).
- Done, `crates/db`: migration `0002_academics_students.sql` (academic_years, classes,
  subjects, class_subjects, staff, sections, section_teachers, students, enrollments,
  guardians, student_guardians, school_sequences; all with UUID v7 keys, `school_id`, sync
  columns, soft delete; `custom` JSONB on students, guardians, staff; grants the new
  permissions to existing system roles). Repositories `academics`, `staff`, `students`
  (numbering under a row lock, directory query with filters/sort/paging/teacher scope,
  duplicate finder, photo stored in the DB and never selected with the row), `guardians`
  (shared records, sibling query, search by name or digit prefix). Every mutation audited.
- Done, `crates/api`: `/academic-years`, `/classes` (+ `/subjects`), `/sections`,
  `/subjects`, `/staff` (+ `/assignments`), `/students` (list, create with guardians and
  enrollment, `check-duplicates`, get, patch, `withdraw`, `enrol`, `photo`, guardian
  link/unlink), `/guardians`, `/settings/school` (student number prefix). Teacher section
  scope enforced in `CurrentUser::student_scope`: a teacher sees only sections they are class
  teacher of or teach in, and gets 403 on other students. School codes may now contain hyphens
  (so `KHI-MC` works as the number prefix).
- Done, UI: Students directory (server-side search/filter/sort/paging, 50 per page), add/edit
  form (inline validation, live duplicate warning, 409 dialog with "Save anyway", guardians
  sub-form that links existing records by phone/CNIC), profile page (tabs Details, Guardians,
  Fees/Attendance/Results "Coming soon"; enrollment history, siblings, photo upload/remove,
  withdraw/re-admit dialog), Teachers & staff page (list, edit dialog with assignments),
  Settings page (student number prefix + academic structure: years, classes with subjects,
  sections with class teacher, subjects). All strings in English and Urdu.
- Done, demo data: generator adds guardians shared by siblings (~900 for 1,200 students),
  subjects per grade, B-Forms, addresses, admission dates, staff phones/CNICs; loader writes
  the academic year, 13 classes, 39 sections with class teachers, subject assignments, 1,200
  students with enrollments and guardian links (≈18 s locally).
- Tested: core 32 unit tests; db 16 integration tests (7 new: years, classes/sections/
  subjects/assignments, numbering, duplicates/withdraw/photo/audit, guardians/siblings/
  directory, staff logins, migration grants); api 11 end-to-end tests (5 new incl.
  `teachers_read_only_their_own_sections`); demo-data 6; vitest 54 (9 new for directory,
  form, duplicate dialog, profile, withdraw). Screenshots of the new pages in en/ur at
  1366×768 with a mocked API: no console errors, no horizontal scroll.
- Not done / notes: photos are stored in PostgreSQL (≤ 512 KB) rather than on disk so backups
  stay self-contained; the Fees/Attendance/Results tabs are placeholders by design; the demo
  loader links each student to one guardian (father) only.

### 2026-10-30 — Stage 2: Fees (branch `m1-stage-2-fees`)
- Branch note: at the time of writing GitHub still showed the Stage 1 pull request open, so this
  branch was started from the Stage 1 tip (`ae1258f`) rather than `main`; once Stage 1 merges
  the pull request diff reduces to the fees commits.
- Done, `crates/core`: `fees` module with exact-decimal arithmetic (`rust_decimal`, 2 places,
  half away from zero): fee policy (sibling percent + rule, late percent, due day),
  `compute_voucher` (gross → sibling discount → capped concessions → net monthly → arrears →
  total due), `late_fee` after the due day unless waived, voucher status derivation incl.
  `carried`, ledger totals, carry-forward and month helpers, payment methods. New permission
  `fees.approve` (admin, principal). 12 unit tests covering rounding, both sibling rules,
  concession caps, the 15th/16th boundary, waiver, partial and reversed payments, carry-forward
  across months and academic years.
- Done, `crates/db`: migration `0003_fees.sql` (`fee_heads`, `fee_structures`,
  `fee_concessions`, `fee_vouchers`, `fee_voucher_lines`, `fee_receipts`; receipts are made
  immutable by a trigger, reversals are negative rows with a reason). Repository `fees`:
  policy, heads, structure, concessions, voucher generation under the school sequence lock
  (`V202605-00001`, one-time heads on the first voucher only, idempotent per student and
  month), arrears assessment that marks earlier vouchers `carried`, late-fee assessment,
  waivers, cancellation, payments with over-payment and closed-voucher checks, reversals,
  ledger, defaulters, daily collection summary. Every money change is audit-logged.
- Done, `crates/api`: `/fees/*` routes (see spec §6.3); permissions enforced server-side.
- Done, UI: Fees page with tabs Vouchers (filters, totals footer, generate dialog), Collect
  (lookup and pay), Defaulters, Collections (daily summary by method), Setup (policy, heads
  with one-click defaults, structure grid per class). Student profile Fees tab shows the
  ledger with pay / waive / cancel / reverse / concession actions gated by permission.
  Printable voucher (school + parent copies, reference box) and receipt pages; print CSS keeps
  the light theme; "PDF" is the print dialog's Save as PDF. English and Urdu strings.
- Done, demo data: Tuition/Exam/Admission heads, structure per grade, April and May vouchers
  with ~55 % paid on time, ~15 % paid late (incl. Kuickpay and half payments): 2,400 vouchers,
  851 receipts (≈28 s locally).
- Tested: core 44 unit tests (12 new); db 20 integration tests (4 new: policy/structure/
  generation/sibling rules, payments/reversals/immutability, late fee/waiver/carry-forward
  chain, defaulters/collections); api 13 (2 new incl. accountant-cannot-approve and
  teacher 403); demo-data 6; vitest 69 (15 new: money helpers, ledger permissions and
  actions, pay dialog validation and late warning, voucher list totals and generation, policy
  editing). fmt, clippy, eslint, prettier and tsc clean.
- Review follow-up: the base for percentage concessions is now a policy option,
  `concession_base` = "On gross fee" (default, the original behaviour) or "After sibling
  discount" (stacked). Setup tab shows a short explanation and a worked example that follows
  the entered sibling percent, in English and Urdu. Changes are audit-logged with old and new
  values (asserted in a db test). Tests: core 2 new (both modes for a student with a sibling
  discount and a concession, fixed amounts unaffected, 100 % cap, old stored policies still
  read as gross), db 1 new (generation in both modes, April voucher untouched after the
  switch), api assertions for default/round-trip/invalid value, vitest 2 new (worked example
  and save, Urdu rendering).
- Not done / notes: the `collections` summary covers one day at a time (no date range yet);
  voucher PDF files are produced through the print dialog rather than generated server-side;
  bank/1Bill/Kuickpay integrations are manual reference entry only, as specified.

### 2026-10-30 — Stage 3: Attendance (branch `m1-stage-3-attendance`)
- Branch note: GitHub still showed pull requests #1–#3 open and `main` at the initial commit
  when this stage started, so the branch was cut from the Stage 2 tip (`975a8c0`). Once those
  merge, the pull request diff reduces to the attendance commits.
- Done, `crates/core`: `attendance` module (statuses with present as the default, staff
  statuses, summaries with the attendance percentage, holiday spans, weekend days, day kind,
  month and school-day helpers, weekend validation); new permission `attendance.correct`
  (admin, principal). 5 unit tests.
- Done, `crates/db`: migration `0004_attendance.sql` (`holidays`, `attendance_sheets`,
  `attendance_entries`, `staff_attendance`, grant of `attendance.correct`). Repository
  `attendance`: weekend setting, holidays, section roster, sheet submission with one entry per
  enrolled student in a single bulk insert, corrections that update only what differs and
  audit each changed entry, sheet history query, student history and summary, monthly section
  entries, absentee and daily status reports, staff attendance upserts with audit. 5
  integration tests.
- Done, `crates/api`: `/attendance/*` and `/dashboard` (spec §6.4). Teachers are limited to
  their own sections; corrections need `attendance.correct` (teachers get
  `403 already_submitted`); weekends, holidays and future dates are refused; staff attendance
  needs `teachers.manage`. 3 end-to-end tests.
- Done, UI: Attendance page with tabs Mark (section + date, everyone present, keyboard
  ↑ ↓ / P A L V / Enter, note per exception, summary line, submit or correct, history dialog),
  Monthly register (students × days, weekends and holidays shaded, totals and %), Absentees
  (date and class, guardian phone), Staff (present/absent/leave with note), Calendar (weekend
  days, holidays). Student profile Attendance tab (summary cards and days). Dashboard card
  shows today's percentage, "x of y sections marked" and chips linking to each unmarked
  section. English and Urdu strings.
- Done, demo data: Sunday off, Labour Day and Eid holidays, every section marked on each of
  the 47 school days of April and May (≈4 % absent, 2 % late, 1 % leave) by its class
  teacher, staff attendance for the same days.
- Tested: core 51 unit tests (5 new); db 26 integration tests (5 new); api 16 (3 new); demo
  data 6; vitest 79 (8 new: keyboard marking and exception-only payload, locked sheet for
  teachers, admin correction with history, holiday notice, staff save, calendar edits,
  dashboard card and no-school day, student view). fmt, clippy, eslint, prettier and tsc clean.
- Not done / notes: per-period attendance is out of scope for Lite v1 (daily only, as the
  task list specifies); the register and absentee views are on screen only, printing and
  Excel export arrive with Stage 6; the dashboard's other cards remain placeholders until
  Stage 7.

### 2026-10-30 — Stage 4: Exams, results and report cards (branch `m1-stage-4-exams`)
- Started from `main` after pull requests #1–#4 were merged (main `2cd360a`).
- Done, `crates/core`: `exams` module (default assessments whose weights must total 100,
  grading scheme with inclusive bands, pass mark and validation, percentage and totals with
  half-away-from-zero rounding kept at two decimals, weighted year result over the assessments
  held, competition-ranked positions, mark validation, sheet workflow states); new permission
  `exams.approve` (principal). 8 unit tests.
- Done, `crates/db`: migration `0005_exams.sql` (`assessment_types`, `assessment_max_marks`,
  `mark_sheets`, `marks`, grant of `exams.approve`). Repository `exams`: assessments, weights,
  grading (settings key), maximum marks locked once marks exist, marks entry with validation
  and change-level audit, submit (complete sheets only) → approve → reopen with audit, raw mark
  rows for results. 3 integration tests.
- Done, `crates/api`: `/exams/*` (spec §6.5). Setup needs `academics.manage`; teachers enter
  marks only for their assigned subjects/sections or as class teacher; approval needs
  `exams.approve`; result sheets with analysis and positions; report cards per student and per
  section with weighted year results and attendance. 1 end-to-end test covering the whole flow.
- Done, UI: Examinations page with Marks entry (subject list with status and progress, grid
  with validation, absent tick, Enter to move, save / submit / approve / reopen by permission),
  Results (result sheet, subject analysis, print), Report cards (list, print one or all) and
  Setup (assessments and weights with live total, maximum marks per class, grading scheme).
  Student profile Results tab. Report card and result sheet print pages reuse the light print
  CSS; one card per page. English and Urdu strings.
- Done, demo data: default assessments, maximum marks for every class and subject (20, 20,
  50, 100), Test 1 and Mid-year marks for every section and subject (≈2 % absent), all
  submitted by the class teacher and approved by the principal.
- Tested: core 59 unit tests (8 new); db 29 integration tests (3 new); api 17 (1 new); demo
  data 6; vitest 84 (5 new: marks validation, save payload and submit, approve/reopen for the
  principal, result sheet rendering, report card rendering, weights total check). fmt, clippy,
  eslint, prettier and tsc clean.
- Not done / notes: positions are computed for every assessment (the task list marks them
  optional); report cards and result sheets print through the print dialog, there is no
  server-side PDF; Excel export of result sheets arrives with Stage 6.

### 2026-10-30 — Stage 5: Encrypted backup and restore (branch `m1-stage-5-backup`)
- Started from `main` after pull request #5 was merged (main `d04630e`).
- Done, `crates/core`: `backup::archive` (`.mbk` format: readable header, AES-256-GCM payload
  with the header as associated data, per-file key wrapped for the school's X25519 public key
  via ephemeral Diffie–Hellman + HKDF-SHA256, SHA-256 trailer), key set v2 with the public key
  derived from the DEK, `change_password` (recovery key kept; applies to new files only),
  `with_public_key` for pre-stage-5 key sets. 5 new unit tests (round trip with password and
  recovery key, wrong password and wrong DEK, byte flips in header/payload/trailer, a forged
  header with recomputed checksum, truncation, password change semantics).
- Done, `crates/db`: migration `0006_backup.sql` (audit actions `backup`, `restore`,
  `backup_password_failed`; `backup_runs`). Repository `backup`: dependency-ordered COPY dump
  in a repeatable-read transaction, restore that truncates and reloads every table in one
  transaction with user triggers disabled and re-enabled, schema version check, record counts,
  run history with audit at start and finish. 2 integration tests.
- Done, `crates/api`: backup service (settings, manual run, pruning, preview, restore, password
  change, unlock, status) and `/backup/*` routes (spec §6.6); scheduler task started by
  `madrasa-server` and the desktop shell (once a minute: run when past the time and none
  succeeded today; retry failures after an hour); dashboard carries the backup status. 1 unit
  test for the due rule, 2 end-to-end tests (round trip with data changed in between, wrong
  password and wrong recovery key audited, tampered and non-backup files refused with 422,
  password change, pruning, permissions).
- Done, UI: Backup page (status with 2-day warning and last error, Back up now, schedule and
  folder settings, file list with Restore → preview dialog showing date, school, app version,
  counts in the backup versus now and the schema check → confirm with password or recovery key →
  logout; restore from any path; password change with the "new backups only" warning; run
  history; one-time unlock form when the key set predates stage 5). Dashboard card "Last
  backup". English and Urdu. 6 component tests.
- Tested: core 64 unit tests (5 new); db 31 integration tests (2 new); api 19 (2 new) + 1 unit;
  demo data 6; vitest 90 (6 new). fmt, clippy, eslint, prettier and tsc clean.
- Not done / notes: the folder is a path typed or pasted into the settings (no native folder
  picker yet; the Tauri dialog plugin is not bundled); a restore made with an older app version
  is refused rather than migrated forward; the scheduler runs only while the app is open (Lite
  has no system service), which the nightly default assumes.

### 2026-10-30 — Stage 6: Excel/CSV import wizard (branch `m1-stage-6-import`)
- Started from `main` after pull request #6 was merged (main `733a31b`).
- Done, `crates/core`: `imports` module (fields for students + guardians, staff and opening
  balances with English and Urdu heading aliases, header auto-mapping, cleanup of text,
  digits, dates, phones, CNICs, gender, relationship, money and class names, row validation,
  in-file duplicate keys). 6 unit tests with messy inputs.
- Done, `crates/db`: migration `0007_imports.sql` (`import_batches`, `import_batch_rows`);
  repository `imports` (batches, effects, rollback that soft-deletes created rows, cancels
  vouchers and restores old values); `fees::create_opening_balance`; student and staff
  lookups by number, legacy ID and CNIC. 1 integration test.
- Done, `crates/api`: import service (xlsx/csv parsing with calamine and csv, templates,
  saved mappings, preview and apply decided against classes, sections, existing records and
  in-file duplicates, skip/update/merge, guardians linked by phone or CNIC, enrollments,
  opening-balance vouchers, rollback) and `/imports/*` routes; `/export/*` routes writing
  `.xlsx` (rust_xlsxwriter) or `.csv` with BOM for seven lists. 2 end-to-end tests using
  generated messy files (Urdu digits, day-first dates, odd headings, blank rows, duplicates,
  unknown class, bad B-Form, semicolon CSV with BOM).
- Done, UI: Import page (type → file → columns → check → done, template downloads, mapping
  table with sample values and remembered mappings, duplicate policy, preview grid with
  editable cells on error rows and an error-row CSV download, import, history with roll
  back) and Export to Excel/CSV buttons on students, staff, fee vouchers, defaulters,
  absentees, attendance register and result sheets. English and Urdu strings. 2 component
  tests.
- Tested: core 70 unit tests (6 new); db 32 integration tests (1 new); api 21 (2 new) + 1
  unit; demo data 6; vitest 92 (2 new). fmt, clippy, eslint, prettier and tsc clean.
- Not done / notes: files are read in the browser and sent as base64 (fine up to the 5,000-row
  limit; no streaming); a merged duplicate does not change the student's section; exports are
  one list at a time (no "export everything").

### 2026-10-31 — Stage 7: Pilot readiness (branch `m1-stage-7-pilot`)
- Started from `main` after pull request #7 was merged (main `1905ca8`).
- Done, year rollover: `madrasa_db::rollover` (preview and apply: promote one class up, top
  class graduates, chosen students repeat or leave, sections recreated with class teachers,
  fee structure and assessment types copied, new year activated, old year kept, audited;
  unpaid balances carry into the new year's first voucher as before), `/academic-years/rollover`
  endpoints, and a "Roll over year" dialog under Settings → Academic years (preview table,
  carried balance, warning when the year is young, exceptions by student number). 1 db test,
  1 api test, 2 vitest tests.
- Done, permissions: `docs/permissions.md` lists every permission against the four roles and
  a core unit test (`matrix_matches_docs`) fails if the document and the code ever differ.
- Done, dashboard: active students and staff, fees collected since the first of the month
  (net of reversals), defaulters past their due date with the outstanding total, today's
  attendance and the last backup, each shown only with the matching read permission.
- Done, performance check: `madrasa-demo load --yes --full-year` and the ignored test
  `crates/demo-data/tests/perf.rs` load the pilot profile (1,200 students, 120 staff, a full
  year of fees and attendance) and time the key queries. Measured on this build machine
  (debug build, local PostgreSQL 16):

  | Data loaded | Count |
  | --- | --- |
  | Students / staff | 1,200 / 120 |
  | Fee vouchers / receipts | 8,400 / 5,071 |
  | Attendance sheets (179 school days × 39 sections) | 6,981 |
  | Marks sheets | 642 |
  | Load time | 140 s |

  | Query | Time |
  | --- | --- |
  | Students directory, page of 50 | 17 ms |
  | Students search by name | 10 ms |
  | Fee vouchers for a month, all classes | 49 ms |
  | Defaulters as of today | 80 ms |
  | Student ledger totals / vouchers | 2 ms / 1 ms |
  | Daily collection summary | 1 ms |
  | Attendance status of every section | 60 ms |
  | Register entries for a section and month | 14 ms |
  | Absentees today | 69 ms |
  | Student attendance summary for the year | 1 ms |
  | Section marks / student marks for the year | 5 ms / 6 ms |
  | Full backup dump | 2.1 s |

  Every key screen is served by queries well under the one-second target; the UI adds only
  rendering time.
- Done, user guide: `docs/user-guide/en.md` and `docs/user-guide/ur.md` (setup, students and
  import, fees, attendance, exams, backup, year end).
- Done, release build: the existing tag-triggered Release workflow builds the Linux `.deb`
  and AppImage and the Windows NSIS installer; it now also runs manually
  (`workflow_dispatch`) and uploads the installers as artifacts. The procedure is in
  `docs/RELEASING.md`. CI still builds all bundles on every push.
- Tested: core 71 unit tests (1 new); db 33 integration tests (1 new); api 22 (1 new) + 1
  unit; demo data 6 + 1 ignored performance test; vitest 94 (2 new). fmt, clippy, eslint,
  prettier and tsc clean.
- Not done / notes: the rollover keeps section names and class teachers but does not move
  subject assignments to the new sections (teachers reassign them under Teachers); a
  rollover cannot be undone (restore a backup instead); installers are unsigned.

### 2026-10-31 — Automatic late fees (branch `m1-auto-late-fees`)
- Started from `main` after pull request #8 was merged (main `4c5ba9e`).
- Done: `fees::assess_due_late_fees` adds the policy's late fee to every unpaid or partly paid
  voucher past its due date that has no fee yet, in one pass per school, idempotent; the
  api `late_fees` module runs it at start and after every local midnight (date checked once a
  minute so a PC that slept through midnight catches up; a failed pass retries after ten
  minutes), from the server binary and the desktop shell; `POST /fees/late-fees/run`
  (`fees.manage`, optional `as_of`, never in the future) runs it by hand and returns the count
  and total. Waived vouchers are never re-assessed; paid, carried and cancelled ones are left
  alone; a zero late fee percent switches the pass off.
- Done: every late fee assessment (automatic, at payment or at carry-forward) is now its own
  audit action `late_fee` with the voucher before and after; automatic ones have no actor.
  Migration 0008 extends the audit CHECK and adds a partial index for the daily scan.
- Done: spec §5.5 and §6.3, user guide (en, ur), TS client (`runLateFees`, `LateFeeReport`).
- Tested: db `automatic_late_fees_apply_once_after_the_due_date_and_respect_waivers` (due day
  adds nothing, day after adds 10% to both vouchers, second pass adds nothing, audit trail
  `create, late_fee` by the system actor with old and new amounts, defaulters and ledger show
  the fee, waiver stands through later passes, partial payment keeps its one fee, zero percent
  adds nothing); api `late_fee_pass_adds_fees_once_keeps_waivers_and_is_audited` (403 for a
  teacher, future date refused, same figures through the API, `/audit` holds two `late_fee`
  entries); api unit `runs_at_start_and_once_per_day`. fmt, clippy, eslint, prettier and
  tsc clean.
- Done: every "today" in the API now comes from one place, `madrasa_api::clock::today()`
  (the PC's local calendar date, which is the school's in Lite): dashboard, defaulters,
  collections, absentees, attendance edit limits, payment and reversal dates, default
  admission and leaving dates, import defaults, and the late fee pass. Before this the
  routes used the UTC date, which is yesterday until 05:00 in Pakistan. The UI's date defaults
  (`src/lib/dates.ts` `todayIso`) use the local date too instead of `toISOString()`, which
  had the same fault. A school time zone setting will replace the machine's zone in `clock`
  without touching the callers. vitest test for `todayIso`.
- Not done / notes: no UI button for the manual run (the pass runs on its own; the endpoint is
  there if one is wanted).

### 2026-10-31 — Schools outside Pakistan (branch `m1-international`)
- Started from the head of pull request #9 (`bf5224c`); to be rebased onto `main` once #9 is
  merged (the branch carries no other changes).
- Done, school profile: `country`, `time_zone` columns on `schools` (migration 0009, which
  also allows any academic year start month 1–12), `madrasa_core::locale` tables of
  countries (25), currencies (25, two minor units only) and IANA time zones (`chrono-tz`),
  `GET /system/locale`, `PATCH /schools/current`, Settings → School profile card. The API
  keeps the profile in `AppState` and the clock takes the school's zone from it.
- Done, setup wizard: country select (sets currency, time zone and the usual year start),
  month select 1–12, currency and time zone selects; the country's school weekend is written
  at setup.
- Done, country rules: Pakistan keeps the 13-digit CNIC / B-Form and 11-digit phone rules;
  elsewhere the ID field takes the country's name (`National ID`, `Emirates ID`…) and 3–40
  characters, phones 7–15 digits with optional `+`. Applied in the student and staff
  endpoints and in the import. The ID field was already optional.
- Done, grades and imports: `K`, `KG`, `Kindergarten`, `Grade N` share class keys; the class
  preset is K–12 for US/CA; imports accept first + last name columns, a single
  parent/guardian column (stands in for the father's name), month-first numeric dates for
  the US, "Homeroom", "Enrollment date", "Job title", "Hire date" and similar headings;
  guardian email is imported. Required-field checks (API and wizard) know the alternatives.
- Done, printing: vouchers and receipts show the school's currency code instead of `PKR`.
- Tested: core 78 unit tests (locale 4, imports 3 new); api `international.rs`:
  `us_school_setup_defaults_and_country_rules` (country validation, US defaults, weekend
  Sat+Sun, free-form ID and US phone accepted, bad phone refused, profile change, locale
  lists) and `maple_ridge_register_imports_in_full` (a generated US-style register of 1,123
  students and 40 staff: every column auto-mapped, preview 1,123 creates and 0 errors, apply
  creates all, month-first dates, names joined, parent as father, K and "Grade 10" matched,
  staff titles, +1 phones and hire dates); vitest 96 (setup wizard country logic). fmt,
  clippy, eslint, prettier and tsc clean.
- Not done / notes: the owner's `Madrasa_Demo_MapleRidge_USA.xlsx` did not reach this session
  (no attachment arrived in the sandbox), so the test builds an equivalent workbook with the
  same shape and counts (`crates/api/tests/international.rs`); run the wizard on the real
  file and look at the preview before trusting the mapping. UI labels still say "Class" and
  "CNIC" in Urdu for Pakistani schools; only the ID label follows the country. Currency
  symbols are not yet used in list screens (amounts stay unlabelled there).

### 2026-10-31 — v0.1.0-alpha test report fixes (branch `fix/alpha-test-report`)
- Started from `main` after #9, #10 and #11 were merged (`da005a8`, tagged v0.1.0-alpha).
- Done, staff logins: `POST /staff/{id}/login` (username, password, role), `PATCH` (role,
  on/off) and `POST …/login/password`, all behind `users.manage` (principal, admin); the
  Staff dialog's *Login account* box offers Create login, role select, "Can log in" switch
  and Reset password. `roles::set_role` replaces a user's roles (soft-deletes the others,
  audited); `users::set_password` is audited as `password_reset` (migration 0010); a user
  cannot disable their own account. `StaffView` gains `login_active`.
- Done, imports: numbered guardian headings (`Guardian 1 …`, `Parent 1 …`, `Primary
  guardian …`) map to the first guardian and `Guardian 2 …` / `Secondary …` to a new second
  guardian (linked as non-primary); `Family ID` is a field, stored in `custom.family_id` on
  the student and the guardians it creates, and a later row with the same family id and
  guardian name reuses the guardian, so siblings arrive linked (index in migration 0010).
- Done, sheet selection: `POST /imports/parse` picks the sheet named after the import kind
  over a read-me sheet (`pick_sheet`); with several sheets the wizard shows a picker before
  the mapping step, preselected the same way (`src/lib/sheets.ts`), and re-parses if the
  user picks another sheet.
- Done, Linux compatibility: CI and Release build the Linux bundles on `ubuntu-22.04` so
  they run on Debian 12/13 and Ubuntu 22.04+; a workflow step fails if the binary needs a
  glibc newer than 2.35. TESTING.md states the minimum versions.
- Tested: api `staff_logins` (accountant refused; validation of role/username/password;
  teacher enters marks but 403 on fees, settings and users; role change to accountant flips
  that; principal resets the password, old one fails; disable blocks login, self-disable
  refused; audit holds `password_reset` and never a hash); `international` Maple Ridge test
  rebuilt with a Read Me sheet first, Guardian 1/2 groups and Family IDs (1,123 students,
  "Students" sheet picked, every column mapped, 0 errors, second guardian linked
  non-primary, siblings share one guardian record and list each other, staff read from the
  same workbook, explicit `sheet` honoured); core `numbered_guardian_headers_…` and api
  `pick_sheet` unit tests; vitest `pickSheet` and an ImportPage sheet-picker test.
- Not done / notes: no UI for listing all user accounts (Settings → Users) yet; logins are
  managed from the staff record only. Family IDs link siblings only when the guardian name
  matches across rows (a misspelt name makes a second guardian record).

### 2026-10-31 — Second alpha test report (v0.1.0) fixes (branch `dev/alpha2-test-report`)
- Started from `main` after #12 was merged (`8fad981`).
- 1 Guardian matching: `guardians::find_matching` now needs the name with the phone (ID
  number alone still matches); family id + name first; `find_by_phone` feeds a preview
  warning when a phone is on file under another name (database or earlier rows of the same
  file); the student form uses the same rule. Test: `guardians_never_merge_on_phone_alone`
  (four students, one phone: family and name+phone link, a different name does not; the
  warning appears; siblings and the sibling discount follow the corrected guardians; the
  student form does the same).
- 2 Setup: `first_year` creates and activates the running academic year
  (`first_year_start`), `default_classes` the country's classes with section A; the wizard
  ticks the classes box by default; the year dialog offers all months and defaults to the
  school's start month and the current year (`src/lib/months.ts`). Tests: api
  `setup_creates_the_first_year_and_default_classes_so_import_works_at_once` (import right
  after setup), `setup_without_the_flags_creates_no_year`, unit tests for the year rule and
  the preset, vitest for the month helpers and the wizard request.
- 3 Teacher UI: `NavItem.permission` hides Fees, Settings, Backup and Import (and anything else
  the role lacks) from the sidebar; routes are wrapped in `RequirePermission` showing a "You
  don't have access" page; the staff API blanks phone, email and ID for callers without
  `teachers.manage`. Tests: api `teachers_do_not_see_colleagues_contact_details`, vitest
  `visibleNavItems`.
- 4 Currency: `useMoney()` formats every amount with the school's symbol (`Rs 2,500.00`,
  `$ 40.00`); the `Amount` component, dashboard, pay dialog, policy example, rollover dialog
  and printouts use it. Tests: `withCurrency` unit test; the fee screen tests now expect the
  symbol.
- 5 Import: rollback asks for confirmation (dialog); new fields status, city, state, postal
  code (students) and staff type, subject/department, grades (staff) are stored (status on
  the row, the rest in `custom`); the preview lists unmapped columns; the wizard's state
  lives in `importDraft` and survives navigating away; the problem-row filter and the error
  download keep their tests. Tests: api
  `new_import_fields_are_stored_and_unmapped_columns_are_reported`, core field test, vitest
  for the draft store and the confirmation dialog.
- 6 "No policy yet": not present on `main` (the policy card loads the defaults); nothing to
  change.
- 7 Small items: linked guardians are editable on the student form (`guardianDrafts`,
  `guardianPatches`, PATCHed on save; new guardians added while editing are linked); the
  desktop shell refuses to start as root with a plain message (`root_check`); TESTING.md no
  longer says PKR only and follows the wizard's steps and the classes checkbox.
- Not done / notes: no Settings → Users list; the import draft is kept for the app session
  only (not across restarts); teacher redaction applies to the staff API, the attendance
  screens never showed contact details.

### 2026-11-01 — Pre-pilot polish (branch `dev/pre-pilot-polish`)
- Started from `main` after #13 was merged (`4b7a3e7`, tagged v0.1.2-alpha).
- 1 Version: versions bumped to 0.1.3 everywhere; `madrasa_api::VERSION` = Cargo version or
  `MADRASA_RELEASE` from the tag at build time; the Release workflow checks the tag against
  `Cargo.toml` and sets the variable; `scripts/set-version.sh`; `/system/features` carries
  `version`; Help → About shows version and edition. Tests: unit test that package.json,
  tauri.conf.json and Cargo agree; api test that `/health` and `/system/features` report
  `VERSION`; shell test for the About panel.
- 2 Settings → Users: `GET /users` with staff link and last login, `POST /users`,
  `PATCH /users/{id}`, `POST /users/{id}/password`, sharing the staff-record login helpers
  (`routes/staff.rs`); `UsersCard` with role select, "Can log in" switch, Reset password and
  Create login (staff without a login only). Tests: api
  `users_page_lists_logins_with_staff_links_and_manages_them`; vitest `UsersCard` (list,
  role/disable/reset, create).
- 3 GitHub Actions on Node 24: checkout, setup-node, cache, upload-artifact and
  pnpm/action-setup moved to their v5 lines in CI and Release.
- 4 Demo school in the wizard: `POST /setup/demo` loads the demo school and finishes setup
  with the chosen administrator; the wizard's first step offers it, marked as demo data.
  Tests: api `demo_school_setup_loads_sample_data_and_finishes_setup` (small size: 60
  students, 12 staff, active year, is_demo, setup done once); vitest wizard path.
- Not done / notes: the demo loader takes a minute or two on a real install (1,200 students,
  debug figures were ~140 s for the full-year variant); the wizard shows a spinner. The
  version string on dev builds is the plain Cargo version.

### 2026-11-05 — LAN mode and marks via Excel (branch `dev/lan-mode`)
- Started from `main` after #14 was merged.
- 1 LAN mode (ADR 0002, spec §6.13): `crates/api/src/lan.rs` (self-signed identity with
  SHA-256 fingerprint, TLS listener via `axum-server`, pinned-certificate reqwest client,
  loopback proxy, UDP discovery beacon and `discover`/`probe`); desktop shell `mode.rs`
  (`mode.json`: standalone | server | client) and `backend.rs` (server: database + loopback
  API + TLS on `0.0.0.0:8471` + beacon on UDP 47121; client: pinned proxy only); Tauri commands
  `get_mode`, `set_mode`, `network_info`, `discover_servers`, `probe_server`; UI `ModeGate` +
  `ModePage` (three choices, port and firewall note for the server, discovery list / manual
  address / fingerprint confirmation for the client) and Settings → Network. Tests: `lan`
  unit tests (fingerprint, URL normalisation, identity persistence, discovery round trip);
  `crates/api/tests/lan.rs`: pinning (wrong fingerprint refused, right one accepted, 401 and
  502 relayed) and eight teachers logging in and saving marks and attendance at once through
  TLS and the proxy with 403s on fees, settings and other sections; desktop `mode.rs` unit
  test; vitest `ModePage` (standalone, server with port, client discovery + confirm, manual
  address error).
- 2 Marks via Excel: `GET /exams/sheet/template` (students, roll numbers and max marks
  pre-filled) and `POST /exams/sheet/upload` (same validation and `save_sheet` as on-screen
  entry; any issue → nothing saved and `issues[{row_no, message}]`; otherwise a draft to
  submit and approve). Marks entry has **Download Excel sheet** and **Upload filled sheet**.
  Tests: `crates/api/tests/marks_excel.rs` (template → bad row rejected with row number →
  fixed sheet saved → submit → approve); vitest MarksTab download/upload.
- Docs: TESTING.md §6 (server PC, Windows Firewall `netsh` command, client PCs) and tasks 16
  and 17; user guide en/ur; spec §6.13 and §7.
- Not done / notes: the NSIS installer does not add a firewall rule (the hook could not be
  written in this session); Windows shows its own "allow on private networks" prompt on first
  listen and the exact `netsh` command is on the mode page, under Settings → Network and in
  TESTING.md. Multi-PC use is tested in CI against a real TLS listener and proxy on one
  machine; a real two-PC Wi-Fi check is on the hand-test list.

### 2026-11-05 — Network settings for existing installs, demo password error (branch `dev/network-settings`)
- Started from `main` after #15 was merged (v0.1.4).
- Report: an install upgraded from 0.1.3 showed neither the mode screen nor a Network card.
  The card only rendered in server or client mode, and an upgraded install had no saved mode
  at all. Now `ModeConfig::current` treats an install with a `pg` folder but no `mode.json`
  as standalone (no question on upgrade), and Settings → Network is shown in every mode for
  `settings.manage`: current mode, a server's addresses/port/fingerprint/firewall note, a
  client's server/fingerprint, and **Change**, which opens the same chooser as the first
  start (`ModeChooser`, shared with `ModePage`). `set_mode` on a running install stops the
  backend cleanly (database included, `Backend::stopped`) and restarts Madrasa in the new
  mode after replying, so the card can say so. Tests: desktop
  `an_upgraded_install_with_a_database_is_standalone_until_changed`; vitest `NetworkCard`
  (standalone → server switch with restart notice, server details, client details, absent
  in the browser build); `ModePage` tests kept.
- Setup wizard: the demo-school dialog validated both passwords with one message under the
  backup field; it now shows the error under the field that is short. Test: vitest
  `shows a short demo password error under the field it belongs to`.
- Version 0.1.5 (`scripts/set-version.sh`).

## M2 — Lite complete

### 2026-11-06 — Stage 1: Report engine and student reports (branch `dev/m2-stage-1-reports`)
- Started from `main` after #16 (v0.1.5). Migration `0011_reports` (audit action `report`).
- Report document model (`madrasa_api::reports`), catalogue with typed parameters, and
  three renderers: JSON, Excel (export module) and PDF typeset in-process with typst 0.15 and
  Inter + Noto Nastaliq Urdu compiled in (`crates/api/fonts`, OFL). Urdu PDFs are shaped and
  right-to-left; tested by rendering.
- `GET /reports` and `GET /reports/{code}` (`reports.read`), every run audit-logged.
- Student reports: list, class strength, admissions and withdrawals, guardian contacts,
  birthdays, missing data; English and Urdu from one string table (`reports/text.rs`).
- Reports page: library by module, parameter form built from the catalogue (year, class →
  section, status, month, date range), on-screen table with groups, subtotals and total,
  PDF and Excel downloads in the current language, print.
- Tests: unit (text table complete in both languages; catalogue; PDF: data never markup,
  pagination, Urdu RTL source and render), integration `crates/api/tests/reports.rs` (every
  student report against seeded data, Urdu labels, xlsx and pdf bytes, 400/403/404, audit),
  vitest `reports.test.tsx` (library, parameters, run, downloads, Urdu RTL); shell test
  updated now that Reports is a real module.
- Notes: PDF rendering adds typst to the API crate (longer compile, ~2 MB of fonts in the
  binary). Teachers do not hold `reports.read`; stage 2 opens exam and attendance reports to
  them for their own sections.

### 2026-11-06 — Stage 2: Fees, attendance and exams reports (branch `dev/m2-stage-2-reports`)
- Started from stage 1 (rebased on `main` once #18 merged). No migration.
- Fees: collection by day and method, monthly collection, defaulters by class with ageing,
  student ledger, concessions register, voucher register, late fees, billed vs collected by
  head (proportional split, noted). Attendance: monthly register (day columns), attendance
  by section, absentees for a period, below-threshold list, staff attendance. Exams: result
  sheet, merit list, subject analysis, grade distribution, failing by subject, report cards
  (one page per student in the PDF, same content as the on-screen card).
- Access per report: office roles with `reports.read` run everything; teachers run attendance
  and exam reports for their own sections with `attendance.read`/`exams.read` (catalogue
  filtered, 403 elsewhere). New parameter kinds: assessment, single date, number, student
  number; the Reports page builds the controls and seeds them from the URL, and a `?run`
  link runs at once (dashboard shortcuts for today's collection and today's absentees).
- Tests: `crates/api/tests/reports_stage2.rs` (every report against seeded fees, attendance
  and marks, figures cross-checked with `/fees/collections`, `/fees/defaulters`,
  `/attendance/register` and `/exams/results/section`; Urdu; teacher scope and 403s); unit
  tests for money formatting, the text table and report-card PDFs (three cards → three pages
  in both languages); vitest for the new controls, URL seeding and auto-run.
- Notes: payments are not recorded per fee head, so the head-wise report allocates each
  voucher's payments across its lines in proportion and says so.

### 2026-11-06 — Stage 3: Custom report builder (branch `dev/m2-stage-3-builder`)
- Migration `0012_report_definitions` (table + `reports.manage` granted to principal and
  admin); new permission in `madrasa_core::permissions` and `docs/permissions.md`.
- `madrasa_api::reports::builder`: field catalogue for nine sources (students, guardians,
  fee vouchers, fee receipts, fee balances, attendance entries, attendance summary, marks,
  staff), typed fields with bilingual labels, operators per type, assembly of parameterised
  SQL from catalogue expressions only, grouping with subtotals, limits.
- Endpoints: catalogue, list/create/update/delete saved reports (sharing needs
  `reports.manage`), preview without saving, run a saved report as JSON/PDF/Excel; runs and
  changes audit-logged. Section scope applies to every source but staff.
- UI: builder page (`/reports/custom/new`, `/reports/custom/:id/edit`): data source,
  columns with ordering, filter rows with type-aware controls, sort, group by, limit, share
  switch (hint for those who cannot share), preview, save; the library lists custom reports
  with run/edit/remove and the runner downloads PDF/Excel. Reports is now open to teachers
  (attendance and exam reports only); the custom section is hidden from them.
- Tests: unit (catalogue texts, parameterised assembly incl. an injection attempt, refusals
  for unknown source/field/operator/value); integration `crates/api/tests/reports_builder.rs`
  (catalogue in Urdu, preview rows and grouping, validation, private vs shared saving and
  listing, run as xlsx/pdf, audit, edit/delete rights, every source runs, teacher scope);
  vitest `builder.test.tsx` (build/preview/save, edit without share rights, library with
  edit/remove/download, hidden from teachers); `backup` migration count → 12.

### 2026-11-06 — Stage 4: Board Creator and board result import (branch `dev/m2-stage-4-boards`)
- Migration `0013_boards` (six tables; `import_batches.kind` gains `board_results`).
- `madrasa_core::boards`: bands, paper outcomes, candidate totals and status, positions.
- `madrasa_db::boards`: boards, exams (classes, papers matched by name so results survive
  edits), candidates (pre-filled roll numbers, written back to the student), results upsert.
- API `routes/boards.rs`: CRUD, bulk registration, the computed result sheet, result import
  in both layouts with guessed/remembered mapping, preview with row errors, apply as an
  import batch, rollback through the existing batch endpoint; `/students/{id}/board-results`.
- Reports: board result sheet, merit list, pass rates, student board result (new `board_exam`
  parameter kind). Demo data: BISE Karachi with SSC Part I (grade 9) and Part II (grade 10),
  every student registered with results.
- UI: Examinations → Boards tab (boards with bands, exams with classes and papers,
  candidates with editable roll numbers, result import: file → layout → column matching →
  check → import, undo); board results on the student profile; Reports pick a board exam.
- Tests: core unit tests (bands, outcomes, totals, positions); route unit tests (header
  guessing, marks cells); integration `crates/api/tests/boards.rs` (boards, exams, candidates,
  wide import with three kinds of error, long re-import that replaces and is rolled back,
  sheet figures, student results, four reports incl. Urdu PDF, deletes); vitest
  `boards.test.tsx`; `backup` migration count → 13; demo setup test covers the loader.

### 2026-11-06 — Stage 5: Terms and assessment components (branch `dev/m2-stage-5-terms`)
- Migration `0014_terms`: `terms` table; `assessment_types` gains `term_id`, `kind`
  (entered/calculated) and `formula`; every existing year gets one term "Year" (100) holding
  its assessments, so nothing changes for existing schools.
- `madrasa_core::exams::Formula` (sum, average, weighted, best of N) with validation (same
  term, distinct, no self-reference, no cycles) and evaluation; term and year weights
  validated per group.
- `madrasa_db::exams`: terms CRUD and weights, `create_component`/`update_component`,
  `create_default_structure` (one or two terms), per-term weight validation.
- API `routes/exam_terms.rs` (`/exams/terms`, `/exams/terms/weights`, `/exams/structure`);
  `routes/exams.rs` evaluates calculated components on read (`marks_for`/`evaluate_rows`),
  refuses sheets, templates, uploads and maximum marks for them, and builds report cards
  with `terms` and per-subject `term_percents` (year = weighted terms). PDF report cards show
  the term header and term result rows when a year has more than one term.
- UI: Examinations → Setup → *Terms and assessment components*: terms with weights in the
  year, add/remove terms, components grouped by term with kind, weight and "move to" term,
  defaults for one or two terms, add entered component, calculated component editor
  (formula, N, inputs, input weights). Marks entry and maximum marks list entered components
  only; report cards show term columns and term results.
- Tests: core unit tests (formula ops, validation); integration `crates/api/tests/exam_terms.rs`
  (defaults, per-term weights, best-of and weighted components, sheet refusal, computed
  result sheet, report card term/year percentages, two-term defaults, term weights, delete
  and move, PDF); vitest for the setup card (defaults select, formula editor) and the
  two-term report card; `backup` migration count → 14; the schema rules test lists the new
  tables of stages 3–5.

### 2026-11-06 — Stage 6: Subject allocation per student (branch `dev/m2-stage-6-subjects`)
- Migration `0015_subject_allocation`: `class_subjects.is_elective`, `subject_groups`,
  `subject_group_subjects`, `student_subjects`, `enrollments.subject_group_id`; batch kind
  `student_subjects`.
- `madrasa_core::subjects`: the effective-subjects rule (no allocation → every class subject;
  otherwise compulsory + allocated electives) and the subject-list splitter.
- `madrasa_db::subjects`: electives per class, groups CRUD, allocations per section and
  enrolment, `set_allocation` (audited with old/new); `exams::subject_roster`; rollback arm
  for `student_subjects`.
- API `routes/subjects.rs`: groups, section allocations (bulk), one student's subjects, Excel
  template, import parse/preview/apply as a batch. `routes/exams.rs`: rosters, sheet lists,
  save/submit, result sheets (`takes` per cell, totals over own subjects, analysis over
  takers) and report cards follow the allocation; `routes/academics.rs` class subjects carry
  `elective_ids`.
- UI: Settings → Academics: Elective toggle per class subject and a Subject groups card;
  Students → Subject allocation page (class/section pickers, group per student, elective
  checkboxes, set group for everyone, clear, save; Excel sheet download; import with column
  matching, check, import, undo); student profile Subjects tab; result sheet shows "—" for a
  subject a student does not take.
- Demo data: grades 9–12 have Physics, Chemistry, Biology and Computer as electives with the
  groups Pre-Medical and Computer Science; students alternate between them, one per section
  left unallocated; marks are entered for takers only.
- Tests: core unit tests; integration `crates/api/tests/subject_allocation.rs` (electives,
  groups, default-to-all, bulk and single allocation, roster/sheet/submit filtering, result
  totals and analysis, report cards, import with errors, apply, rollback, group removal);
  vitest `allocation.test.tsx`; schema rules test and `backup` migration count → 15.

### 2026-11-07 — Stage 7: Allocation screens (branch `dev/m2-stage-7-allocation`)
- `madrasa_core::allocation::balance`: the section-balancing proposal (sizes within one,
  remainder with the largest, moves from the end of the roll, excluded students untouched,
  deterministic).
- `madrasa_db::allocation`: teacher cells of a year, `set_cell_teacher` (audited), class
  rosters with gender, next free roll number.
- API `routes/allocation.rs`: teacher grid with loads, cell update, class sections view,
  balance preview, moves (keep or reassign roll numbers) through `students::enrol`.
- UI: Teachers → **Teacher allocation** (sections × subjects grid with a select per cell,
  class teacher column, class filter, teaching load list); Students → **Section moves**
  (section cards with size, gender split and capacity, tick students, move to a section with
  the roll-number choice, **Balance sections** preview dialog and apply).
- Tests: core unit tests; integration `crates/api/tests/allocation.rs` (grid, cell set/replace/
  clear, loads, agreement with the staff assignment list, refusal of an untaught subject,
  audit entries, sections view, balance preview with an excluded student, apply with
  reassigned and kept roll numbers, cross-class refusal, teacher 403); vitest
  `moves.test.tsx`.

### 2026-11-07 — Stage 8: Consent manager (branch `dev/m2-stage-8-consents`)
- Migration `0016_consents`: `consent_types` and the append-only `consents` history.
- `madrasa_core::consents`: who needs a consent (all or a class range) and the current state
  from the latest row with yearly renewal (given, refused, withdrawn, expired, missing).
- `madrasa_db::consents`: types CRUD, `record` (audited), history, latest row per student
  and type.
- API `routes/consents.rs`: types, one student's consents with guardians and history,
  section matrix with the count to collect, bulk recording; guardian required for a given
  guardian consent. Reports: missing consents, consents expiring with the year, consent
  form list (new `consent_type` parameter kind).
- UI: Settings → Academics → Consent types card; Students → **Consents** page (section
  matrix, state per cell, guardian per student, recorded-on date, save); student profile
  Consents tab (states, record form, history); Reports pick a consent type.
- Demo data: Photos (once), Trips (yearly) and Data use (either) with most students given,
  a few refused and some missing.
- Tests: core unit tests; integration `crates/api/tests/consents.rs`; vitest
  `consents.test.tsx`; schema rules test and `backup` migration count → 16.

### 2026-11-07 — Stage 9: M2 close-out (branch `dev/m2-stage-9-closeout`)
- Demo data: a shared saved custom report ("Girls by section") so the Reports page shows a
  custom report out of the box; with boards, terms (one "Year" term), subject groups and
  consents already loaded, every M2 feature has demo data.
- docs/permissions.md: descriptions refreshed for allocations, consents, boards and terms (no
  new permissions in stages 5–8; the matrix test still passes).
- Spec sections 5.11–5.17 and 6.14–6.20 checked against the code; TESTING.md tasks 18–25
  and the user guides cover every stage.
- The owner summary below lists what to test by hand and the decisions left open.

### 2026-11-07 — v0.2.0-alpha test report fixes (branch `dev/alpha3-fixes`, v0.2.1)
- B1 backup status restricted to `backup.manage`; B2/B3 vouchers and report cards typeset
  by the report PDF engine with the currency on every amount (`/fees/vouchers/{id}/pdf`,
  `/fees/vouchers/pdf`, `/exams/report-cards/pdf`); B5 payment-reference block by country,
  editable in Settings → School; B7 demo data relative to the install date with the DEMO
  banner on every screen; O1 absence rule per calculated component; O5 rollover keeps every
  class's sections; B4, B6, O3, O2, O8 polish. Spec §6.21.
- Tests: backup (teacher 403), voucher PDF unit and route tests, report-card PDF route,
  payment reference defaults (PK and US) and setting, demo year relative to today, formula
  absence rule (core and route), rollover sections, import rollback keeps re-linked
  guardians, defaulters unpaid months, guardian phone search, allocation warnings; vitest for
  the banner, the absence option, the print buttons and the derived import hint.

## Standard alpha

### 2026-11-07 — Stage 0: Standard foundation (branch `dev/std-stage-0-foundation`)
- `madrasa_core::edition`: feature codes `timetable`, `leave`, `admissions`, `inventory`,
  `directory_login`, `readonly_api`; `hr` replaces `hr_payroll`; `STANDARD_ONLY` lists what
  Standard adds; Lite's list is unchanged (nine modules, asserted by a test).
- API `routes/edition.rs`: `GET/PUT /settings/edition`; `roles::sync_defaults` grants the
  built-in roles their missing defaults on a switch; audited.
- UI: Settings → Edition card (current edition, what Standard adds, switch); sidebar items
  for the Standard modules ("Coming soon" until built), hidden on Lite; feature codes and
  strings (en/ur).
- Tests: core edition tests, `tests/api.rs` (switch both ways, Nexus refused, features
  reload), vitest for the card and the sidebar in both editions.

### 2026-11-07 — Stage 1: Timetable (branch `dev/std-stage-1-timetable`)
- `madrasa_core::timetable`: the timewizer engine vendored (ADR 0003) with its 135 tests;
  kept close to upstream (`#[rustfmt::skip]`, a few clippy allows) so fixes carry across.
- Migration 0017: `timetable_shifts`, `rooms`, `timetable_lessons`, `timetable_rules`,
  `timetables` + `timetable_cards`, `timetable_absences` + `timetable_covers`; permissions
  `timetable.read` (every role) and `timetable.manage` (principal, admin), granted to
  existing roles only on Standard/Nexus installs (Lite roles get them on the edition switch).
- `crates/db::timetable`: CRUD for the above, seeding lessons from the allocation grid,
  `setup_for_year` (Madrasa entities → engine setup), cards replaced per generation/edit.
- API `routes/timetable.rs` + `timetable_jobs.rs`: setup view with pre-check and load,
  background generation with progress and cancel, manual moves/swaps/locks with the
  engine's reasons, publish, views (current, by timetable, own week with cover duties),
  PDF printouts, substitutions (absences, candidates, covers, counts, cover sheet). Reports
  `timetable.section`, `teacher_load`, `free_rooms`, `cover_sheet` (en/ur), hidden on Lite.
- UI: Timetable module (tabs Timetable, Substitutions, and for `timetable.manage` Setup,
  Lessons, Generate); grid by section/teacher/room with a move/swap/lock dialog; shift
  editor (days, periods, times, break); rooms; school rules; per-teacher/section/room
  availability grid; lessons with seeding and load; generation progress and report;
  Dashboard card "My timetable" for teachers. Strings en/ur.
- Tests: core (231 incl. the ported solver), db unit tests, `tests/timetable.rs` (Lite
  refusal, full Standard flow: shifts, lessons, rules, generation on a 4-section school
  with 84 sessions, collision assertions, move/blocked/lock, publish, own week, PDFs,
  reports, absence → candidates → cover → cover sheet, lesson deletion, back to Lite),
  report unit tests, vitest for the grid helper, the page tabs and the Dashboard card.
- Deferred: attendance per period (behind a setting): it changes the Lite attendance
  tables; left for a later stage (noted in TASKS-STANDARD.md).

### 2026-11-07 — Stage 2: Leave (branch `dev/std-stage-2-leave`)
- `madrasa_core::leave`: working days, half days, balances and carry-over, request states,
  overlap checks (unit tests). `StaffStatus::Late` added (accepted by the API on Standard).
- Migration 0018: `leave_types`, `leave_balances`, `leave_requests`,
  `student_leave_requests`; `staff_attendance` gains `late`, `arrived_at` and
  `leave_request_id`; `attendance_entries` gains `leave_request_id`. Permissions
  `leave.read` (every role), `leave.manage`, `leave.approve` (principal, admin); granted to
  existing roles only on Standard installs.
- `crates/db::leave`: types, balances (computed used/pending), carry-over, staff requests
  (create with checks, decide, withdraw) that write and remove `staff_attendance` rows,
  student requests that mark and unmark attendance entries and recount sheets, the hook in
  `attendance::save_sheet`, the approver setting, the staff marks for the register.
- API `routes/leave.rs`: types, settings, balances, carry-over, requests (own or for others,
  decide by `leave.approve` or the configured approver, withdraw), student requests (decide
  by the office or the section's teachers), staff register; `/attendance/staff` takes
  `late` + `arrived_at` on Standard. Reports `leave.balances`, `leave.register`,
  `leave.students` (en/ur).
- UI: Leave module (Staff leave, Student leave, Balances, Staff register; Leave types +
  approver for `leave.manage`), student profile "Leave" tab, staff attendance "Late" with
  time, leave status report parameter. Strings en/ur.
- Tests: core, `tests/leave.rs` (Lite refusal incl. late marks; full Standard flow: types,
  balances, own request, overlap, scope, decisions, attendance marked/protected/unmarked,
  no-approval type, balance limit, weekend-only refusal, approver setting, student leave
  with sheets before and after approval, correction, absentee note, withdrawal, register
  with late time, carry-over, adjustment, reports, type deletion, back to Lite), vitest
  for the page and the register, existing suites updated for the new fields.

### 2026-11-08 — Stage 3: Admissions pipeline (branch `dev/std-stage-3-admissions`)
- `madrasa_core::admissions`: stage kinds, the default pipeline, move rules, the funnel
  (unit tests). `ImportKind::Enquiries` with its field list.
- Migration 0019: `admission_stages`, `admission_applications`, `admission_events`;
  permissions `admissions.read` (principal, admin, accountant) and `admissions.manage`
  (principal, admin), granted to existing roles only on Standard installs.
- `crates/db::admissions`: stages (defaults on first use), applications with filters,
  stage moves recording dated events, linking the created student, the funnel.
  `fees::create_one_off_voucher` for the admission fee.
- API `routes/admissions.rs`: stages, settings (fee head), board, applications CRUD,
  single and bulk moves, conversion (student + enrolment + guardian + voucher in one
  transaction, duplicate check with `force`), offer letter PDF (en/ur). Import engine:
  enquiries preview, apply and rollback. Reports `admissions.funnel`, `by_class`,
  `pending_tests`.
- UI: Admissions module (Pipeline board, Applications list with bulk move, Stages + fee
  head for `admissions.manage`), application dialog with history, move, offer letter and
  the convert dialog; "Admission enquiries" kind on the Import page. Strings en/ur.
- Tests: core, `tests/admissions.rs` (Lite refusals; Standard: default and custom
  stages, applications, validation, moves and history, bulk move, board funnel, offer
  letters, conversion with voucher and guardian, refusals after conversion, duplicate
  check and force, enquiry import with a class error and rollback, reports, back to
  Lite), vitest for the board, the dialog conversion and the reader view.

### 2026-11-08 — Stage 4: Library (branch `dev/std-stage-4-library`)
- `madrasa_core::library`: member kinds, loan rules per kind with validation, due date,
  days late, fine, may-borrow check, renewal rule, waiver cap (unit tests).
- Migration 0020: `library_books`, `library_copies`, `library_loans`; permissions
  `library.read` and `library.manage`, granted to existing roles only on Standard installs.
  New `librarian` login role (Standard/Nexus only) with the library grants plus read access
  to the school, academics, students and staff.
- `crates/db::library`: books with copy counts, copies by accession number, loans (issue,
  renew, return with lost handling, waive, settle to a one-off voucher for students), stock
  by category, most borrowed.
- API `routes/library.rs`: books and copies, member search and member page, the desk
  (lookup, issue, renew, return, waive, settle), settings, stock. Reports
  `library.overdue`, `fines`, `most_borrowed`, `stock`.
- UI: Library module (Desk, Catalogue, Loans, Stock, Settings for `library.manage`),
  librarian role offered in the login dialogs on Standard. Strings en/ur.
- Tests: core, `tests/library.rs` (Lite refusals incl. the librarian role; Standard:
  catalogue and copies, duplicate accession, member search, issue/renew/return with fines,
  limits and overdue refusals, lost copy, waiver, settle to voucher, stock, reports, back to
  Lite), vitest for the desk flow and the catalogue.

### 2026-11-08 — Stage 5: Transport (branch `dev/std-stage-5-transport`)
- `madrasa_core::transport`: month coverage of an assignment, the monthly charge
  (assignment → stop → route), capacity warnings and seats left (unit tests).
- Migration 0021: `transport_vehicles`, `transport_routes`, `transport_stops`,
  `transport_assignments` (one open assignment per student and year); permissions
  `transport.read` (principal, admin, accountant) and `transport.manage` (principal, admin),
  granted to existing roles only on Standard installs.
- `crates/db::transport`: vehicles, routes with their ordered stops (kept, renamed, added or
  removed unless students are on them), assignments that end the previous one, students of a
  section with their stop, rosters, the monthly charge for a student and month, fee by route.
  `fees::generate_vouchers` adds the transport line under the configured fee head.
- API `routes/transport.rs`: vehicles, routes, roster with the capacity warning, students,
  single and bulk assignment with the warning, settings. Reports `transport.manifest`,
  `without_stop`, `fee_by_route`.
- UI: Transport module (Routes with the route and stops dialog, Assign by section with bulk
  assignment, printable Roster, Vehicles, Settings for `transport.manage`). Strings en/ur.
- Tests: core, `tests/transport.rs` (Lite refusals; Standard: vehicles, routes and stops,
  assignment with route, stop and own amounts, a route change that ends the previous
  assignment, students without transport, roster with an over-capacity warning, stop
  reordering and refusals, the voucher line after a fee head is set, reports, back to Lite),
  vitest for the routes dialog, the bulk assign flow and the roster.

### 2026-11-08 — Stage 6: Hostel (branch `dev/std-stage-6-hostel`)
- `madrasa_core::hostel` (and `periods`, shared with transport): monthly charge
  (allocation → room → hostel), bed numbers, occupancy, the leave-out consent rule, overdue
  returns (unit tests).
- Migration 0022: `hostels`, `hostel_rooms`, `hostel_allocations` (one open allocation per
  student and year, one resident per bed), `hostel_register`; permissions `hostel.read`
  (principal, admin, accountant) and `hostel.manage` (principal, admin), granted to existing
  roles only on Standard installs.
- `crates/db::hostel`: hostels and rooms with occupancy, allocations that end the previous
  one (moves keep the history), the board, the monthly charge for a student and month,
  residents with fees outstanding, the register (open with consent checks, close).
  `fees::generate_vouchers` adds the hostel line under the hostel's fee head.
- API `routes/hostel.rs`: hostels, rooms, board with occupancy, residents, allocations,
  register. Reports `hostel.occupancy`, `residents`, `outstanding`.
- UI: Hostel module (Board with the allocate / move dialog, Residents, Register with
  leave-outs and visitors, Hostels with rooms and the fee head). Strings en/ur.
- Tests: core, `tests/hostel.rs` (Lite refusals; Standard: hostel and rooms, double booking
  and missing bed refused, room shrink and deletes refused, the board, a leave that frees a
  bed and a move that keeps the history, register with consent, already-out and
  non-resident refusals, close once, the voucher lines, reports, back to Lite), vitest for
  the board allocation, reader view and the register.

### 2026-11-08 — Stage 7: Inventory (branch `dev/std-stage-7-inventory`)
- `madrasa_core::inventory`: movement kinds and direction, the balance after a movement
  (never negative), recipients, reorder check, purchase cost (unit tests).
- Migration 0023: `inventory_categories`, `inventory_locations`, `inventory_items`,
  `inventory_movements`, `inventory_assets`; permissions `inventory.read` (principal,
  admin, accountant) and `inventory.manage` (principal, admin), granted to existing roles
  only on Standard installs. New `storekeeper` login role (Standard/Nexus only).
- `crates/db::inventory`: categories, locations, items with stock on hand and the reorder
  flag, stock per location, movements with the balance check under a row lock, transfers,
  removal of wrong entries, the period summary, assets.
- API `routes/inventory.rs`: categories, locations, items with detail, stock, movements,
  transfers, recipients (staff, students, rooms), assets. Reports `inventory.stock`,
  `reorder`, `movements`.
- UI: Inventory module (Items with the item dialog, Movements with the movement dialog,
  Stock, Assets, Setup). Store keeper role offered in the login dialogs on Standard.
  Strings en/ur.
- Tests: core, `tests/inventory.rs` (Lite refusals incl. the role; Standard: setup and
  duplicates, items, an issue before stock refused, purchase with cost, issue needing a
  recipient, the reorder flag, a transfer refused over the balance then done in two halves,
  return and write-off, item detail, removing a used purchase refused, deletes refused,
  assets with a duplicate tag and a status change, reports), vitest for the items list and
  reader view, recording an issue with the recipient search and the low-stock warning,
  adding a location.

### 2026-11-08 — Stage 8: Directory login (branch `dev/std-stage-8-directory`)
- `madrasa_core::directory` (settings validation, filter escaping, group-to-role mapping,
  the disabled flag) and `madrasa_core::secrets` (AES-256-GCM sealing); unit tests.
- Migration 0024: `users.auth_source`, `directory_dn`, `directory_synced_at`. Settings
  `directory.config`, sealed `directory.bind_password` and the global `instance.key`
  (created on first use), all redacted in the audit log (ADR 0004).
- `crates/db::directory` (settings, sealed password) and `users::upsert_directory_user`.
- API: `directory.rs` with the `DirectoryClient` trait, `LdapDirectory` (`ldap3`, TLS,
  system roots) and `StubDirectory`; `AppState::with_directory`; the login handler tries
  the directory for non-local usernames with lockout, disabled and unmapped handling;
  `GET /auth/options`; `routes/directory.rs` settings and test connection; `UserSummary`
  carries `auth_source`; 503 `directory_unavailable`.
- UI: Settings → Directory login card (fields, group mapping rows, test connection, hint),
  the login screen hint, a Directory badge in Users. Strings en/ur.
- Tests: core, `tests/directory.rs` against the stub (Lite refusals; settings validation
  incl. TLS, password-before-enable and unknown roles; test connection with a wrong and the
  right bind password and a user lookup; first login creates the account with the mapped
  role and permissions; second mapping order; wrong password, disabled, unmapped, unknown;
  lockout; local admin unaffected; default role; switched off; back to Lite), vitest for the
  card and the login hint.
- Not covered by automated tests: the LDAP wire protocol itself (`LdapDirectory`), which
  needs a real server; see the owner summary for the manual test.

### 2026-11-08 — Stage 9: Read-only API (branch `dev/std-stage-9-readonly-api`)
- `madrasa_core::api_keys`: scopes, usability, the IP allow-list with CIDR matching and
  validation, the rate window, key generation and prefix (unit tests).
- Migration 0025: `api_keys` and the append-only `api_key_calls`.
- `crates/db::api_keys` (create returning the secret once, list, revoke, log a call, the
  call log) and `crates/db::ro` (students paged, sections, attendance per day, fee
  balances, assessments, approved results, the published timetable of a section).
- API: `ro` module served at `/api/ro/v1` with one guard middleware (feature, key, expiry,
  allow-list from the connection's peer address, rate limit with `Retry-After`, ETag /
  `If-None-Match`, call log) and the endpoints above plus `/openapi.json`;
  `routes/api_keys.rs` for Settings; `AppState.ro_limits`; both servers now serve with
  connection info so the allow-list sees the caller.
- UI: Settings → API card (keys, new key dialog showing the secret once, revoke, call log,
  endpoint reference with `curl` examples). Strings en/ur.
- Tests: core, `tests/readonly_api.rs` (Lite has no prefix and refuses the settings;
  Standard: key validation, creation and the hidden secret, no key / wrong key / wrong
  address / good address with an ETag and 304, `X-Api-Key`, paging, sections, a missing
  scope, attendance, balances, timetable, index, OpenAPI, the call log, the rate limit,
  expiry, revocation, a key without an allow-list, results and loans, back to Lite), vitest
  for the card (create and show once, revoke, the reference).

### 2026-11-08 — Stage 10: Close-out (branch `dev/std-stage-10-closeout`)
- Demo data for every Standard module (`crates/demo-data/src/standard.rs`, loaded with the
  demo school and visible once the install is switched to Standard): a morning shift, six
  rooms, lessons seeded from the teacher allocations and a generated, published timetable
  (skipped when the small demo has no lessons or the engine cannot place every lesson in ten
  seconds); three leave types with balances for every teacher, six staff requests (approved,
  rejected, pending) and three approved student leaves; the default admission stages, the
  admission fee head and twelve applications spread along the pipeline; library rules,
  twenty titles with copies and fifteen loans (some overdue); a transport fee head, two
  vehicles, two routes with three stops each and students of six sections on them; a boys'
  hostel with a fee head, six rooms, fifteen residents and a leave-out; inventory categories,
  three locations, twelve items with purchases, issues to teachers and three tagged
  projectors; a read-only API key named *Demo portal*.
- `api_keys::create_with_secret` (demo data only). `LoadReport.standard` summarises it; the
  demo load test asserts the counts.
- TESTING.md section 5: tasks 27–38 for the Standard modules, directory login and the
  read-only API.
- Spec §15 lists every Standard section; the permissions matrix covers every permission and
  the two new roles (checked by `matrix_matches_docs`); the user guide has a chapter per
  module (9–17).

### 2026-11-09 — v0.3.1: fixes from the v0.3.0-alpha Standard test report (branch `dev/v0.3.1-standard-fixes`)
- Done, B-1 timetable: demo staff full names are unique (the generator re-draws on a clash);
  the engine's teacher check suggests a free short name when initials collide ("AH" → "AHa")
  and only warns, instead of refusing, when two teachers share a full name but their short
  names differ; the year setup gives every teacher a unique short name (initials, then more
  letters of the surname, then a number) so the generated timetable is never blocked by
  initials; the demo seeder records a plain-language note (and a warning in the log) when
  the timetable cannot be generated or published, the setup API returns the notes, and the
  wizard's last step lists them under "Some demo data could not be loaded". The full and the
  small demo school load with a published timetable.
- Done, B-2 library fines: settling a fine through a fee head adds a line to the student's
  voucher for that month (`fees::add_to_month_voucher`, get-or-create), the way transport and
  hostel charges do, instead of opening a second voucher.
- Done, B-3: TESTING.md title and file names say v0.3.1-alpha. B-4: chalk and printer toner
  are seeded below their reorder level, so the reorder flag and the reorder report have data.
  B-5: the role validation message for staff logins and the users API lists all six codes
  (principal, admin, accountant, teacher, librarian, storekeeper).
- Done, B-6: conflict messages no longer end in ".." (the API added a full stop to rule
  messages that already had one); hostel list routes check the edition before parsing the
  query, so a bad query on Lite is "feature unavailable", not a validation error; moving an
  application to Test scheduled / Interviewed / Offered stamps the test, interview or offer
  date when it is empty (a date already entered is kept); a hostel's kind is enforced on
  allocation (boys' hostels take boys, girls' hostels girls, mixed anyone) and the demo
  residents are boys in the boys' hostel; student search accepts `search` as well as `q`.
  The demo wizard says "fees and attendance up to this month".
- Tested: core unit tests (teacher name check with suggestion and warning, suggested short
  names, hostel gender rule), db unit test for unique teacher short names, demo generator
  test for unique names, demo load test asserts a published timetable with no notes (and a
  second load with three teachers for 39 sections asserts the visible note), API
  tests: library (fine joins an existing voucher; store keeper login through /users; one full
  stop), hostel (girl refused in a boys' hostel and vice versa; bad queries on Lite are 403),
  admissions (stamped and kept dates), staff logins (role message), students (`search`),
  demo setup (`notes` is empty); wizard test for the notes panel.
- Left: nothing from the report. Version 0.3.1.

## Nexus alpha

### 2026-11-11 — Stage 0: Design (branch `dev/nexus-0-design`)
- Done: `docs/adr/0005-nexus-hub-and-sync.md` (hub server in `crates/nexus`, one
  PostgreSQL schema per school, joining and leaving, the sync engine with field-level
  timestamps, head office winning same-field conflicts, receipts and attendance always
  merged, the overwrite log, network-wide reports, backup key escrow, Docker, Azure and
  Google Cloud packaging) and `docs/TASKS-NEXUS.md` (nine build stages).
- The spec describes Nexus in one line (§2), so the design fills the gaps from the request
  and from what the code already guarantees: all 84 tables have an `id` key and an `hlc`
  stamp, nothing is hard-deleted, and every update writes a fresh stamp. That lets change
  capture be one generic database trigger, attached only when a school joins.
- Tested: nothing to test; documents only.
- Left: stages 1 to 9.

### 2026-11-11 — Stage 1: Hub foundation and container (branch `dev/nexus-1-hub`)
- Done: `crates/nexus` (`madrasa-nexus` binary) with configuration from environment
  variables only, its own migrations in a `nexus` schema (`hub_users`, `hub_sessions`,
  `hub_settings`, append-only `hub_audit_log`), first-run setup behind a one-time token,
  login with lockout, logout, hub users with three permissions (`nexus.admin`,
  `nexus.reports`, `nexus.escrow`), the audit log endpoint, and `madrasa-nexus healthcheck`.
  `deploy/nexus/`: Dockerfile (cargo-chef dependency layer, non-root user, self health
  check), Compose file (hub, PostgreSQL 16, optional Caddy for HTTPS, loopback-only by
  default), `.env.example`. `scripts/nexus-smoke.sh`. CI job "Nexus hub image". Spec §16,
  `docs/nexus/deploy.md`, hub section in `docs/permissions.md`.
- Tested: 7 unit tests (configuration, secrets hidden from debug output, permission codes)
  and 6 database-backed tests (setup once and only with the token, generated token, login
  and lockout, logout, hash-only session storage, permission checks, the last
  administrator rule, audit rows without secrets, append-only log, hub tables in their own
  schema). The image was built on the development machine with the real build steps and the
  Compose stack was started there: both containers healthy, smoke test passed, process
  running as uid 10001. One step could not run on that machine (`apt-get install
  ca-certificates`, blocked by its network proxy); CI builds the unmodified Dockerfile.
- Left: stages 2 to 9. The image is not yet published anywhere (stage 8).

### 2026-11-11 — Stage 2: Sync engine, capture and field-level merge (branch `dev/nexus-2-sync`)
- Done: `madrasa_core::sync` (the table policy for all 84 tables, the wire format, the
  merge decisions and the per-record merge plan as pure functions); migration
  `0026_sync.sql` (five bookkeeping tables, the generic capture trigger, a number-safe row
  encoder); `madrasa_db::sync` (switch capture on and off, queue a full snapshot parents
  first, collect a batch, apply a batch with the merge plan, acknowledge, the overwrite log
  passed to the other side, parked records with reasons). Restore keeps the change counter
  consistent. Spec §16.3.
- How "head office wins" is decided: by whether this side has an unsent change to the same
  field, not by clocks. The stamps are kept per field for replays and for the log. A school
  PC with a wrong clock cannot win or lose a conflict because of it.
- One refinement of ADR 0005's wording: a replay is recognised by comparing a change's stamp
  with the latest stamp already received from the other side for that field (not with the
  local stamp), which is exact where the ADR's sentence was approximate. Spec §16.3 has
  the precise rule.
- One deviation from the schema rules, on purpose: the five `sync_*` tables have a UUID v7
  key and `school_id` but not `updated_at`, `updated_by`, `deleted_at` or `hlc`. Those
  columns exist for syncing, and the bookkeeping is never synced. The rules test says so.
- Tested: 16 unit tests in core (field rule on both sides, attendance rule, replays, equal
  values, excluded columns, table order, version check) and 10 database tests with two real
  databases as school and hub copy: the policy covers every table; an unjoined school has no
  triggers and queues nothing; a first upload reproduces every synced table exactly;
  password hashes never leave; different fields of one record both survive; a same-field
  conflict resolves to head office with the same log entry on both sides, in both
  directions; a replayed batch changes nothing, even after a later local edit; a child that
  arrives before its parent and a duplicate student number are parked with a reason and go
  in later; a record of another school is refused; leaving removes every trigger and keeps
  the data. A whole demo school (20,687 records) uploads in 42 batches in under four
  seconds on the development machine and matches table for table.
- Left: receipts and attendance merging (stage 3). Nothing calls the engine over the
  network yet (stage 4).

### 2026-11-11 — Stage 3: Receipts and attendance always merge (branch `dev/nexus-3-merge`)
- Done: `madrasa_db::sync::special` and migration `0027_sync_receipts.sql`. Receipts: union
  of both sides; a voucher's paid amount is the sum of its receipts on each side and its
  payment status follows; two receipts with one number are both kept (the later one gets a
  suffix); a receipt reversed on both sides is reversed once. Attendance: sheets, entries
  and staff records made separately for the same section, student or staff member and day
  fold into one; the later mark stands whichever side made it; the earlier mark is logged;
  sheet totals are counted again. Spec §16.4.
- Receipts stay immutable for users. The database trigger allows exactly two things, only
  while a received batch is being merged: changing a receipt's number and nothing else,
  and removing a duplicate reversal. A test shows every other change is still refused,
  even during a merge.
- Found while testing: number sequences are not synced, so a hub copy that issued receipts
  would reuse the school's numbers. The merge handles it (both kept, one renumbered), and
  the alpha console issues no receipts. If head office is ever to take payments it needs
  its own number series. Written down in the spec.
- Tested: 3 more unit tests in core and 9 database tests using the real fee and attendance
  repository functions on both copies, each scenario run with either side syncing first:
  receipts taken on both sides add up on the voucher and both are on both sides; receipts
  that together overpay are both kept; a receipt reversed on both sides is reversed once
  with the removed reversal in the log; receipts stay immutable outside a merge; two sheets
  for one day fold into one with one live mark per student and correct totals; different
  days simply combine; a school correction made after a head office correction stands;
  staff attendance folds the same way; a merged day keeps syncing normally. The earlier 10
  engine tests and the whole-demo-school upload still pass. Repeated four times to check
  for timing dependence.
- Left: nothing calls the engine over the network yet (stage 4).

### 2026-11-11 — Stage 4: Joining and leaving (branch `dev/nexus-4-join`)
- Done, hub: the school register and invitations (migration `0002_schools.sql`), one
  PostgreSQL schema per school created on join, transactions that can see exactly one
  school, the join and sync endpoints, removing a school, purging an archive, sending
  everything again, and bringing school schemas up to date when the hub starts.
- Done, school: feature `nexus_link`, the link as an audited setting, the sync token sealed
  with the instance key, an HTTPS client, `madrasa_db::sync::round` (one round: push, pull,
  acknowledge), `GET/POST /nexus/link…`, a background task every five minutes, and the
  check at start that change capture matches the link. Settings → School network (Nexus)
  in the desktop app, English and Urdu.
- Found and fixed while testing end to end: writing "last synced" as a setting was audited,
  the audit row was itself a record to send, and every sync left one record pending for the
  next. The last sync time and error now live in `sync_state` (migration
  `0028_sync_status.sql`), which is local bookkeeping.
- Lite gains one feature code, `nexus_link` (the choice to join); the test that Lite has
  exactly its nine core modules now says nine plus that. Nothing else changes for a school
  that does not join: a test asserts it has no triggers and queues nothing.
- Tested: hub tests (5): invitations work once, expire and can be revoked, and the code is
  stored only as a hash; a school joins, uploads and syncs both ways through the hub's
  endpoints; two installs with identical ids, codes and data never see each other, the
  hub's tables are invisible from inside a school's transaction, and purging one leaves the
  other complete; leaving and removal; sending everything again. End-to-end tests (3) with
  a school's API and a hub talking over real HTTP: join, first upload, edits both ways,
  head office winning a conflict with the log visible at the school, permissions, leaving
  with every record intact and joining again; removal told to the school; the hub going
  away (a status, nothing lost); a restart. Component tests (6) for the settings card. The
  whole workspace suite and the frontend suite (193 tests) pass.
- Not verified here: a school reaching a hub over real HTTPS on the internet. The tests use
  `http://127.0.0.1`, which the client allows for this computer only. The first real
  deployment is a hand test (TESTING.md, stage 9).
- Left: stages 5 to 9.

### 2026-11-11 — Stage 5: Network-wide reports (branch `dev/nexus-5-reports`)
- Done: five hub reports (network summary; enrolment by school and class; fees billed,
  collected and outstanding by school and month; attendance by school and month; sync
  health), each as JSON, CSV or Excel, in English or Urdu, for all joined schools or one,
  over a period of up to two years. Permission `nexus.reports`; every run audited.
  Spec §16.6.
- The enrolment and collection figures come from the same queries the school's own reports
  use, run in each school's schema. Money is never added across currencies: the fees
  report totals per currency.
- Tested: 6 unit tests (catalogue in both languages, periods, money and percentage
  formatting, CSV and Excel output, the text table complete in both languages) and one
  database test with two demo schools (one in PKR, one in USD) and a third school that
  left: every reported figure is compared with the school's own database; the school that
  left is in no figure but is listed in the sync report; one-school filter, Urdu headings,
  CSV and Excel downloads, refused periods and formats, permissions, audit entries.
- Left: stages 6 to 9. The reports have no screen yet (stage 7).

### 2026-11-11 — Stage 6: Backup key escrow (branch `dev/nexus-6-escrow`)
- Done: a joined school can leave a sealed copy of its backup key with head office
  (Settings → Nexus, with the backup password), see whether head office holds it and
  whether it is still the current key, and take it back. Head office sets escrow up with
  an escrow passphrase (at first-run setup or later), sees which schools have left a key,
  and releases one with the `nexus.escrow` permission, the passphrase and a reason. The
  released key is a printable code shown once. Restore, and setting a new backup password,
  accept it as a third way in. Spec §16.7.
- A release cannot be hidden: after its next sync the school writes it into its own audit
  log and Settings → Nexus shows who released the key, when and why.
- Safety: the hub stores only sealed keys and its own private key wrapped by the
  passphrase, so a copy of the hub database opens nothing. A deposit is bound to its
  school. Five wrong passphrases stop that user's releases for fifteen minutes. Neither the
  passphrase nor a key is ever logged or audited.
- Decision made here, stricter than ADR 0005: when a school leaves, is removed or is
  purged, its sealed key is erased at once, and only a joined school's key can be released
  (a school that is no longer joined could not be told about a release).
- Tested: 6 unit tests of the cryptography (wrong passphrase, tampering, another school's
  deposit, another hub's key, passphrase change, the printable code and typing mistakes);
  3 hub database tests (setup, permissions, deposit, release, audit without secrets, the
  school shown and confirming, another school kept out, a copied deposit refused, lockout,
  the sealed key erased on withdrawal, leaving, removal and purge); one end-to-end test
  over real HTTP (a school's API leaves its key, makes a real backup, head office
  releases, the school records the release at sync, restores the backup with the released
  key, sets a new password with it, takes the key back); 5 new screen tests.
- Not done, said plainly: the hub has no screen yet, so setting escrow up and releasing a
  key are API calls until stage 7. The app cannot replace a backup data key, so a released
  key keeps opening that school's backups; it must be kept like the recovery key.
- Left: stages 7 to 9.

### 2026-11-11 — Stage 7: Hub console and head office corrections (branch `dev/nexus-7-console`)
- Done: the hub serves its own web console (English and Urdu, right to left): first-run
  setup, sign-in, the school register with invitations, sync state, the overwrite log and
  held records, removing a school and deleting an archive, network-wide reports with Excel
  and CSV downloads, corrections, backup key escrow (set up, release, list of releases,
  change the passphrase), head office users and the activity log. It is a second build of
  the desktop app's components (`pnpm build:console`); the container image now ships it.
  Spec §16.8.
- Done: head office corrections. An administrator can correct names and contact details of
  a joined school's students, guardians and staff, and the school's name and city. The
  school receives the change at its next sync; a school edit of the same field loses and
  is logged on both sides; other fields are untouched. Both audit logs say head office made
  the change. Money, marks, attendance and accounts cannot be corrected from head office.
- Tested: 2 hub database tests (a correction reaches the school; head office wins a
  collision with the log row on both sides; different fields both stand; a phone emptied;
  the school's name; refusals for other fields, other kinds, other schools' records,
  schools that left, and users without the permission) and 2 unit tests; 1 hub test that
  the console's files are served with the security headers, that console addresses return
  the page and that the API is not shadowed; 14 screen tests of the console (setup,
  sign-in and sign-out, pages by permission, invitations, remove and delete with their
  confirmations, reports and downloads, corrections sending only what changed, escrow
  setup and release shown once, users, money shown exactly). The image's smoke test now
  loads the console.
- Tried by hand in a real browser against a local hub and a local demo school of 1,200
  students: setup, sign-in, invitation, the school joining and uploading, reports and an
  Excel download, a correction arriving at the school after its sync, escrow setup, Urdu
  layout, sign-out. No browser errors. Not tried by hand: releasing a key from the console
  (the demo school has no backup password; the release itself is covered by the stage 6
  tests).
- Left: stages 8 and 9.

### 2026-11-11 — Stage 8: Deployment templates (branch `dev/nexus-8-deploy`)
- Done: an Azure Bicep template (`deploy/nexus/azure`: Container Apps, PostgreSQL Flexible
  Server, Log Analytics) and a Google Cloud Terraform module (`deploy/nexus/gcp`: Cloud Run,
  Cloud SQL, Secret Manager, an Artifact Registry cache of the image), each with an example
  parameters file and a step-by-step guide in `docs/nexus/deploy.md`. The release workflow
  now builds the hub image and publishes it to GitHub Container Registry on a tagged
  release. Operations notes: backing up the hub database, upgrading (hub before schools),
  a leaked sync key, a leaked password, what to watch.
- Checked: CI builds the Bicep template and its example parameters (`az bicep build`,
  `az bicep build-params`) and validates the Terraform module (`terraform validate`) on
  every change.
- **Not done, said plainly: neither template has been deployed.** No Azure subscription or
  Google Cloud project was available, and the tools could not be run on the build machine,
  so the only check is CI's. The first real deployment is a manual test for the owner.
- **No image is published yet.** The first appears with the next tagged release, and GitHub
  will create the package as private: an owner must make it public before Azure or Google
  Cloud can pull it.
- Not built: replacing a school's sync key in place. The guide says what to do instead
  (remove the school and invite it again).
- Left: stage 9.

### 2026-11-11 — Stage 9: Close-out (branch `dev/nexus-9-closeout`)
- Done: `madrasa-nexus demo-network --yes` fills an empty hub with three generated schools
  (320, 220 and 140 students; one billing in another currency), each in its own schema, so
  the console, reports and corrections can be tried before any real school joins. It
  refuses a hub that already has schools. TESTING.md section 7 (tasks 39 to 48, and the
  cloud deployment nobody has done yet). README status. Spec §16 checked against the code
  (tables, endpoints, commands); permissions document checked.
- Tested: 1 database test of the demo network (three separate schools with no shared ids,
  no password hashes, reports over all three with totals per currency, a correction, the
  refusal to load twice, removal and purge) and the command run by hand against a scratch
  database (with and without `--yes`, and a second time).
- Fixed on the way: a Standard timetable test failed once in CI on a branch that changed no
  Rust code. The generator works against the clock, and the test assumed the first session
  of whatever arrangement came out had a free slot to move to. It now takes the first
  session that has one. No product code changed.
- Left: nothing in docs/TASKS-NEXUS.md. See the summary below for what is not proven.

### 2026-11-12 — v0.4.1: the release image build (branch `dev/v0.4.1-nexus-image`)
- What happened: the v0.4.0-alpha Release run built the desktop installers but failed in
  the Nexus hub image job. The version bump to 0.4.0 changed `Cargo.toml` and the package
  files but not `Cargo.lock`, which still named 0.3.1; the image is built with
  `cargo build --locked`, which refuses that. CI on `main` failed in its own image job on
  the same commit, for the same reason, but the tag had been pushed a minute after the
  bump, which had not gone through a pull request. The desktop builds and the Rust jobs do
  not use `--locked`, so they passed.
- Fixed: `Cargo.lock` is in step again (only this workspace's six entries changed) and the
  version is 0.4.1.
- So that it cannot recur quietly:
  - `scripts/set-version.sh` now updates `Cargo.lock` itself and stops with an error if it
    cannot; before, a failure to do so was swallowed.
  - `scripts/check-lockfile.sh` compares the two files and then asks cargo. CI runs it in
    the Rust job (a named step, before the long builds) and, in its quick form, at the top
    of the image job. The Release workflow has a new *Preflight* job that checks the tag
    against the version and runs the same check; the installers and the image wait for it.
  - CI's image job already ran on every pull request and push; it now also passes a release
    name into the build, as the Release workflow does, and the smoke test checks that the
    hub reports it.
- `docker/build-push-action` v6 → v7, `docker/login-action` v3 → v4,
  `docker/setup-buildx-action` v3 → v4: the versions that run on Node 24 (checked in each
  action's `action.yml`).
- Docs: `docs/RELEASING.md` (bump through a pull request, commit `Cargo.lock`, tag only a
  green commit), TESTING.md and the deployment examples name 0.4.1.
- Tested: the failure was reproduced locally (`cargo metadata --locked` refuses the old lock
  file with the same message as the Release log) and passes after the fix; the check
  script fails on the old state and passes on the new; the version script was run for
  0.4.1 and refuses `0.4.1-alpha`. The image build itself and the new workflow steps are
  proven by CI on this pull request. **The Release workflow's own changes (Preflight, the
  new action versions in the publishing job) run only on a tag or a manual run, so they are
  not exercised by this pull request.**

## Parent app alpha

### 2026-11-12 — Stage 0: Design (branch `dev/parent-0-tasks`)
- Done: `docs/adr/0006-parent-app.md` and `docs/TASKS-PARENT-APP.md` (eight stages). The
  app talks only to the Nexus hub; parent accounts live at the hub and are opened by the
  school with one-time access codes; a parent sees only their own children; only approved
  results are shown; notices and messages are school records that sync; messages are
  add-only and not instant.
- Tested: documents only.

### 2026-11-12 — Stage 1: School records, notices and messages (branch `dev/parent-1-records`)
- Done: school migration 29 (`notices`, `messages`, `message_reads`), their sync rules,
  four permissions (`parents.manage`, `notices.manage`, `messages.reply`,
  `messages.view_all`) granted to the built-in roles, and the school API for notices and
  conversations. A conversation is with the class teacher of the child's section; the
  principal reads all and answers none; a teacher cannot open another teacher's class.
  Everything is refused, with a plain message, in a school that has not joined a hub.
  Spec §17.1.
- Changed from the task list: no new feature flag. The parent features hang off
  `nexus_link`, which every edition already has, and work only while the school is joined,
  so the feature lists of Lite and Standard are exactly as before.
- A trap avoided: the migration grants the new permissions to existing roles, and it runs
  both on a school and on the hub's copy of that school. Two different records for the
  same grant could never both be stored and would have waited at every sync for ever. The
  grants now get an id computed from the role and the permission and are not queued for
  sending, so both copies hold the same records. A test simulates the upgrade on both
  copies and syncs them.
- Tested: 5 unit tests (message and notice limits, when a notice is shown, previews); 3
  database tests (messages from both sides all kept and read marks not colliding; a notice
  with its classes reaching the hub and a withdrawal following; the migration's grants
  identical on both copies); 1 school API test (roles, the class-teacher rule, a class
  changing teacher, the not-joined refusal, validation, audit entries without message
  text, records queued for the hub).
- Left: stages 2 to 7. No screen yet (stage 4), no parent accounts yet (stage 2).

### 2026-11-12 — Stage 2: Parent accounts and access codes (branch `dev/parent-2-accounts`)
- Done: parent accounts at the hub (phone number and password), one-time access codes that
  a school asks for and hands to a guardian, and the links from an account to guardian
  records. A parent can check whose code it is, activate it, sign in and out and change the
  password. The school can see who has access and end it. Spec §17.2.
- One code, three outcomes, by the phone number the parent gives: a new account; a school
  added to an existing account (its password is needed); or a new password, when the
  guardian already has that account. The last is how a forgotten password is handled: the
  school issues a new code. There is no SMS or email.
- Safety: codes, passwords and tokens are stored as hashes only; five wrong passwords lock
  an account for fifteen minutes; a parent session opens nothing in the head office console
  or the school sync API and the reverse; the logs carry no code, password, token or phone
  number; the school sees only the last four digits of the phone number.
- Tested: 2 more unit tests (access code format and forgiving input, phone numbers); 2 hub
  database tests (everything above, including two schools on one account, a replaced
  phone, an expired code, a school leaving, and lockout with the school lifting it by a new
  code); 1 end-to-end test over real HTTP from the school's API through a hub.
- Left: stages 3 to 7. A signed-in parent cannot see anything yet (stage 3).

### 2026-11-12 — Stage 3: What a parent can see at the hub (branch `dev/parent-3-data`)
- Done, one calculation for school and hub: the result sheet and report card code moved
  from the school API (`crates/api/src/routes/exams.rs`, `exam_terms.rs`) into
  `madrasa_db::results`. The school API re-exports it; its answers are unchanged (the
  existing exam, report card, PDF, Excel, read-only API and allocation tests pass as they
  were). New `build_approved_report_card`: the same calculation over approved sheets only,
  with a position in class only when every sheet of the assessment is approved. New
  `DbError::Invalid` (a 400 in both servers) for the two formula errors that used to be
  raised in the API layer.
- Done, hub (`crates/nexus/src/routes/parent_data.rs`): `/parent/children` and, for one
  child, overview, attendance by month with month and year summaries, results (the
  approved-only report card), fees (vouchers with lines, receipts, balance), notices for
  the child's class, and the conversation with the class teacher (read, send, mark read).
  Every answer carries the school's last sync time. Spec §17.3.
- Done, scoping: one function (`open`) stands in front of every child route. It checks the
  account's live link to a guardian record of that school, then, in a transaction that sees
  only that school's schema, that the guardian record belongs to the student. Any failure
  is the same `404`.
- Done, messages from the app: written into the hub's copy of the school from the
  guardian's side (audit entry without the text), limited to 20 an hour for one child,
  refused when the class has no class teacher. They reach the school at its next sync.
- Done, cross-origin access for the app on `/parent/…` only: any origin, `Authorization`
  and `Content-Type` headers, no credentials.
- Decision: a voucher carried into a later one shows balance 0 in the app (the school's
  ledger screen shows the carried amount on both); the total owed is the same.
- Decision: the teacher's note on an attendance day, who received a payment, payment
  references and school login ids are not sent to the app.
- Tested: `crates/nexus/tests/parent_data.rs` (2 tests): a parent's own child answers on
  every route; another family's child, a child at another school, own child named under
  another school, unknown ids, a guardian removed from the student, access ended by the
  school and a school that left all give the identical `404` on all nine routes; a refused
  message is not stored; head office, school and made-up tokens get `401`; cross-origin
  headers are present on parent routes and absent on console and sync routes; notices
  respect draft, expiry and class; a message goes app → hub → school and the answer comes
  back; read marks; the hourly limit. `crates/api/tests/nexus_link.rs` (+1, now 6): a real
  school API and a live hub; attendance (month, year, days), fees (balance, every voucher
  figure, receipts) and the overview are compared with the school's own API answers; an
  unapproved Mathematics sheet is not shown and does not count, and after approval and a
  sync the parent's report card equals the school's field for field; a teacher's reply
  through the school API reaches the app. Hub unit test for month bounds.
- Left: stages 4 to 7 (school desktop screens, the app itself, the APK in CI, demo data
  and the hand-test script).

### 2026-11-12 — Stage 4: The school's screens (branch `dev/parent-4-desktop`)
- Done: a **Parent app** area in the desktop app with three tabs: Messages (class teacher
  answers own sections; the principal reads all, read-only), Notices (draft, publish for
  the whole school or chosen classes, last day, withdraw, delete) and Access (who has
  access, give access with a one-time code on a printable slip, new code, end access).
  Spec §17.4.
- Done: the sidebar entry appears only while the school is joined to a school network and
  only for people with one of the four parent app permissions, with the unread count
  beside it. New `GET /parent-app/status` answers that question in one call; a school that
  has not joined gets `joined: false`, never an error. Lite and Standard schools that have
  not joined see no change.
- Done: English and Urdu strings (`pa.*`, 81 keys each).
- Left as it was: the "Parents" sidebar placeholder of the Nexus edition (feature
  `parents_portal`, "Coming soon"). It predates this work and is a decision for the owner
  (see the summary at the end of the parent app work).
- Tested: 14 screen tests in `parentapp.test.tsx` (not joined; tabs follow permissions;
  class teacher reads, is marked read once and answers; principal read-only and never
  marks read; empty state; a notice for chosen classes with the missing-class check;
  withdraw; notice states; the access code slip, shown once and forgotten on close;
  ending access asks first; Urdu; the sidebar entry with its count, hidden when not
  joined, not asked about for people without the permissions), 1 more navigation test,
  and the status endpoint in `crates/api/tests/parent_app.rs`. ESLint, Prettier and tsc
  clean.
- Not done here: looking at the screens in a running app. That is part of the stage 5
  walkthrough against a local hub.
- Left: stages 5 to 7.

### 2026-11-12 — Stage 5: The parent app (branch `dev/parent-5-app`)
- Done: `apps/parent`, a new package in the pnpm workspace. Front end in `src/` (Vite,
  React, TypeScript) built from the desktop app's components, tokens and translations
  through the `@/…` alias; 135 `parent.*` strings in English and Urdu. Screens: welcome,
  access code (also adds a school to an account and sets a new password), sign in, my
  children, and for a child Home, Attendance, Results, Fees, Notices, Messages. Spec §17.5.
- Done: the Tauri 2 mobile shell `apps/parent/src-tauri` (crate `madrasa-parent`, in the
  Cargo workspace). It has no commands and stores nothing; the page may connect to
  `https:` hubs (and to this device for development) only. The Android project itself is
  generated by `tauri android init` and is not in the repository; building the APK is
  stage 6.
- Done, wiring: `Cargo.lock` and `pnpm-lock.yaml` include the new crate and package;
  `scripts/set-version.sh` sets the version in the parent app's `package.json` and
  `tauri.conf.json` too; the hub image's console stage copies the new `package.json` so
  the frozen lock file still matches; CI builds the parent front end (`pnpm build:parent`)
  and `pnpm -r` runs its lint, format, type and test steps.
- Tested: 37 tests in `apps/parent` (hub address rules; the client: token in the header,
  no cookies, the child named in the path, refusals, a lost session, offline; helpers;
  every screen, the empty and error states, sign-out, a second school, Urdu). ESLint,
  Prettier, tsc and the production build are clean. `cargo clippy --workspace` passes
  with the new crate.
- Tried by hand, in a phone-sized browser (390×844, 360×740 and 320×640) against a local
  hub: (1) the demo network, with a family of five children: every screen in English and
  Urdu, no console errors, no failed requests, no sideways scrolling; (2) a real school
  server with the small demo school, joined to that hub: an access code given on the
  desktop Parent app screen (slip checked on screen and in print layout), activated in the
  phone app; a notice published on the desktop appeared on the phone; the parent's message
  reached the class teacher after a sync (sidebar count 1), the teacher answered from the
  desktop, the principal could read but not answer, and the answer appeared on the phone.
  This also covers the look at the stage 4 screens that was left open there.
- Found and fixed while trying it: class names such as `4-A` were reordered inside Urdu
  text (now isolated left to right); Nastaliq lines were cramped at small sizes (taller
  lines in Urdu); "1 unpaid vouchers" (singular added).
- Not done: the app has not been run on an Android phone or emulator. This machine has no
  Android SDK; stage 6 builds the APK in CI. Until someone installs that APK, "works on
  Android" is untested (see the summary at the end of the parent app work).
- Left: stages 6 and 7.

### 2026-11-12 — Stage 6: The Android package (branch `dev/parent-6-android`)
- Done: `scripts/build-parent-apk.sh` (generates the Android project, applies Madrasa's
  launcher icon, builds one APK for 64-bit and 32-bit ARM) and `scripts/sign-apk.sh`
  (aligns, signs, verifies, writes `SIGNING.txt`). Spec §17.6.
- Done, CI: a new job *Parent app (Android APK)* on every pull request and push runs both
  scripts, signs with a throwaway test key and keeps the package as the artifact
  `madrasa-parent-apk`. A further step runs the signing script's release-key path with a
  keystore made on the spot.
- Done, Release workflow: the same two scripts; signs with the release key when the four
  `ANDROID_*` secrets are set, otherwise with a throwaway key (the file is then named
  `…-testkey.apk` and `SIGNING.txt` and a notice say so); attaches the package and its
  `SIGNING.txt` to the draft release after the desktop builds have created it.
- Done: `docs/RELEASING.md` has a section on the parent app: why the signing key matters,
  how to make it, the four secrets, how to check a release, and what is not done (Google
  Play, iOS). The version unit test covers the parent app's version files.
- Checked in CI (run 43278875924, on this branch before the pull request): the Android
  project was generated, the launcher icons were made from Madrasa's icon, the Rust code
  was cross-compiled for both ARM targets, Gradle built a 13.9 MB universal APK, it was
  signed with a test key and verified, and the release-key path produced a verified
  package with the stand-in key. The job passed at the first attempt; the hub image (whose
  build now has to cope with a new workspace member and package) and the front-end job
  passed too.
- **Not checked, and it cannot be from here:** nobody has installed the package on a phone
  or an emulator. The build machine has no Android SDK and no device; CI builds and signs
  but does not start the app. So these are still unknown: whether it installs and opens,
  the keyboard over the forms, the back button, Urdu rendering in the phone's WebView, and
  whether a phone reaches a hub over HTTPS (Android refuses plain `http://`, so a hub on a
  LAN address will not work with the package).
- **Not checked:** signing with a real release key (no secrets exist yet; the path was run
  with a stand-in key), and attaching to a release (no tag was pushed; the attach job runs
  only on a tag).
- Left: stage 7.

### 2026-11-12 — Stage 7: Close-out (branch `dev/parent-7-closeout`)
- Done, demo data: the demo school has three notices (whole school, one class, a draft)
  and one conversation of three messages between the guardian with the most children and
  the class teacher of one of them (`crates/demo-data/src/parent_app.rs`). The hub's demo
  network has them too, and `madrasa-nexus demo-network --yes` now ends by printing a
  parent app access code for one made-up guardian of each demo school;
  `madrasa-nexus demo-parent-codes` prints fresh ones. Spec §17.7.
- Done: TESTING.md section 8, "The parent app" (tasks 49 to 59, how to open the app in a
  browser against a local hub, what a phone needs, and what we have not tested); the user
  guide has a Parent app section in English and Urdu; README mentions the app and its
  folder.
- Checked: `docs/permissions.md` lists the four parent app permissions and matches the
  code (unit test `matrix_matches_docs`); spec §17.1 to §17.7 cover the tables, both APIs,
  the screens, the Android package and the demo data.
- Tested: the demo loader test checks the notices and the conversation (who wrote, to the
  class teacher of the guardian's own child); the demo school of 20,000 records still
  uploads completely and exactly; the hub's demo network test activates a printed code and
  reads every section for each child, finds the conversation and the notices but not the
  draft, and checks that a code works once and that new codes retire unused old ones.
  `cargo clippy --workspace` and the whole `cargo test --workspace` pass locally, as do
  both front ends' lint, format, type and test steps.
- Left: nothing in `docs/TASKS-PARENT-APP.md`. What needs a person is in the summary below.

## v0.5.0-alpha

### 2026-11-13 — Fixes after v0.4.2-alpha (branch `claude/kind-franklin-ac2vjh`)

1. **Restoring an older backup while joined to a hub (serious).** Cause: a backup holds the
   hub link and the record of what was already sent, so after a restore the school believed
   everything was sent while head office still held every record made after the backup, and
   the restored student-number counter issued those numbers again, so new records were
   parked at the hub for ever. Fix (ADR 0007, spec §16.9):
   - The restore asks for a confirmation while joined, with the warning *This school is
     joined to a network. Restoring an older backup will make your data differ from head
     office's copy. Madrasa will ask head office to reset its copy.* (`409
     restore_while_joined` without it). Not joined: no warning, nothing to confirm. A backup
     of another school is refused while joined.
   - The restore keeps the hub link and key as they were just before it, clears the sync
     queues, queues every record and marks the link restored, all in the restore's own
     transaction.
   - The next sync tells the hub first (`POST /sync/restored`) and sends nothing until it
     answers. The hub renames the school's copy to an archive (`a_<id>`, hub migration 5,
     `hub_school_archives`), starts a fresh copy from the school record and logs
     `school_restored`; the school logs the answer. The school then sends everything again.
     Purging the school drops its archives.
   - The Nexus card counts records parked at head office and explains them, and says *In
     step* only when nothing waits to be sent, nothing is parked on either side, the last
     sync worked and no restore waits to be told.
   - User guide (EN, UR): restoring while joined, and leave and join again as the fallback.
2. **Hub image docs.** The image is published with every release (v0.4.1-alpha and
   v0.4.2-alpha were): `docs/nexus/deploy.md`, TESTING.md, the Compose example and the cloud
   examples now pull `ghcr.io/quietbytehq/madrasa-nexus:<version>-alpha` or `:latest`.
3. **Backup key card** reloads after each sync (a release by head office is learned at a
   sync); the Nexus card re-reads its status every minute while joined, so automatic syncs
   show too. Deposit and withdraw already showed the hub's answer at once.
4. **Directory login certificates.** Test connection tells an untrusted, expired, not yet
   valid or wrongly named certificate apart from an unreachable server, with the TLS reason
   underneath. The screen and the user guide say the Madrasa server PC must trust the
   directory's CA (the LDAP client reads that PC's certificate store when Madrasa starts).
5. **Create login when a login exists.** The API names the existing login (`409
   login_exists` with its username and role) and changes nothing; the staff screen shows it
   and asks "Change this login's role?". Changing a role from the staff screen asks too.
6. **The .deb.** The released 0.4.2 package already declared `libwebkit2gtk-4.1-0` and
   `libgtk-3-0`; the failure seen is `dpkg -i`, which does not fetch dependencies (or a system
   too old to have WebKitGTK 4.1). The package now also declares libsoup 3, JavaScriptCore 4.1
   and `libc6 (>= 2.35)` (everything the binary links; the bundled PostgreSQL carries its own
   libraries and needs only libc). CI installs the built package with apt in clean Debian 12,
   Ubuntu 22.04 and Ubuntu 24.04 containers and fails if any library is missing. README and
   TESTING.md say `sudo apt install ./….deb` (and `sudo apt -f install` after `dpkg -i`).
7. **README**: status, download table, current editions, Nexus, the parent app.
8. **CI**: `upload-artifact@v6`, `download-artifact@v7`, `setup-terraform@v4` (Node 24);
   `ubuntu-latest` pinned to `ubuntu-24.04` (desktop builds stay on 22.04 for the glibc floor).
9. **Version 0.5.0** with `scripts/set-version.sh`; TESTING.md tasks 60 to 65.

- Tested: new end-to-end test (school API and a live hub): join, sync, back up, add two
  students, sync, restore the backup (refused without the confirmation), sync → every synced
  table holds the same number of the school's rows on both sides, nothing parked, the old
  copy is in the archive, both logs have it, and two new students with the same numbers as
  the lost ones reach the hub. A school that is not joined restores with no warning. Hub test
  for the re-baseline (only the school itself, with its own record; fresh copy; archive
  kept; other schools untouched; purge drops the archive). Unit tests for the certificate
  messages. API test for `login_exists`. Screen tests: restore warning only when joined;
  card says in step only when nothing is parked; restore notice; the key card reloads after a
  sync; certificate message and details; role change asks first. The existing escrow restore
  test now confirms the network.
- Not tested by me: the clean-container `.deb` install runs only in CI (no container engine
  here); a real directory with an untrusted or expired certificate (the messages are matched
  on the TLS library's texts, which are unit-tested, not on a live server); the restore on a
  real Windows or Linux install by a person (TESTING.md task 60).
- Decision taken: after a restore while joined, the school's data wins; what head office
  changed after the backup (corrections, parents' messages not yet received) leaves the live
  copy and stays in the archive. Rows that belong to no school (instance-wide settings in the
  audit log) are never sent to a hub, by design, and the test counts the school's rows.

## v0.5.1-alpha

### 2026-11-16 — Fixes after the v0.5.0-alpha offline test (branch `claude/kind-franklin-ac2vjh`)

What the test of v0.5.0-alpha found (19 pass, 2 fail, 3 blocked; bugs B1 to B6 and four
observations), fixed and tested. Version 0.5.1.

1. **A payment taken offline was not shown (high).** After Rs 5,000 was taken on a client
   with the server away, that client's ledger still said "unpaid, Rs 9,240": the same money
   could be collected twice. Now the client shows the waiting payment wherever the voucher
   appears (voucher list, ledger, the voucher's page): "Paid (provisional, waiting to send):
   Rs …", and the ledger gives the balance once it arrives. Recording another payment on that
   voucher warns first, offers only what is still to pay, and needs a tick. When the payment
   reaches the server the open screen reads its figures again by itself. Found while testing
   the fix: offline, a voucher never opened on that PC could not be paid at all; a ledger now
   keeps a copy of the vouchers its student can pay while the server answers.
   (`lib/waitingPayments.ts`, `fees/common.tsx`, `PayDialog`, `LedgerView`, `VouchersTab`,
   `PrintPages`; the outbox status carries each payment's voucher and amount.)
2. **`pg/.pgpass` was readable by everyone (high).** The bundled database's password was
   written a second time by the PostgreSQL library, mode 0644. It is no longer written
   (PostgreSQL is given the private `pg/password`), and the old file is removed at the next
   start. Every file and folder Madrasa writes under its data folder is now for the owning
   user only (0600 / 0700; on Windows an access list of the user, SYSTEM and Administrators
   without inheritance), checked and put right at every start: `mode.json`, `tls/`, the
   offline queue, cache and key, backups kept inside the data folder, and the folders
   themselves. New module `crates/api/src/private.rs`.
3. **B1, checks were queued as changes.** `POST /students/check-duplicates` (and the other
   requests that only read: allocation balance, custom report runs, import and board result
   previews) are never queued; offline they answer `offline_check` and the form says
   "Duplicates cannot be checked right now". The waiting count is the number of real
   changes. Big jobs and login management (voucher generation, late fees, timetable
   generation, rollover, users, staff logins, parent access) are refused offline, not queued.
4. **B2, badge and card disagreed for a minute.** One store (`app/hubStatus.ts`) feeds the
   top bar and the School network card; a sync, a join or a leave is published to both the
   moment it answers.
5. **B3, five seconds per screen when the server was silently gone.** Once Offline is known
   the kept copy is served at once; while Reconnecting a read waits one second at most.
6. **B4, slow badge.** Heartbeat every 2 s (2 s timeout), the screen asks its own PC every
   second, and Offline follows the clock (15 s after the last answer).
7. **B5.** A confirmed provisional receipt says "Confirmed — receipt R…" and nothing about
   "not yet confirmed".
8. **Dashboard.** The attendance panel is headed "All sections marked" when none is left
   (and is not shown at all on a new school with nothing to mark).
9. **Student profile.** Madrasa's own notes on a record (`demo`, import keys, anything
   starting with `_`) are not shown and not offered for editing; saving keeps them.
10. **New install.** "No backup yet — run one now" instead of "older than 2 days"; the
    warning comes only once the school itself is more than two days old with no backup.
11. **Closing the server window.** Checked on v0.5.0 first: the window's close request ended
    the program in 0.2 s and left PostgreSQL running, cluster "in production" (2 of 3 closes;
    the next start found it "running already" and stopped it). The shell now waits, up to
    30 s, for the backend to stop the API and shut the database down before it exits.

**Tested (automated).** Rust: outbox unit tests for the check/change split, "3 waiting" for
three changes with duplicate checks in between, the kept copy served at once, the link
timings, a waiting payment naming its voucher and amount; `private` (an old install made
private, the old `.pgpass` removed, a private file private from creation); the backup
folder; backup status on a new and a three-day-old school; `tests/embedded.rs`, which starts
the real bundled PostgreSQL, checks every mode, simulates a v0.5.0 install and checks the
cluster is left "shut down" with no process and no pid file; the shell's
`closing_waits_until_the_backend_has_stopped`. Desktop UI: 259 tests (new: waiting payments on
ledger, list and voucher; the second-payment warning; reload on arrival; the copy of payable
vouchers; badge and card agreeing through three syncs; the one-second pace without redraws;
hidden fields kept on save; the offline duplicate note; backup and dashboard wording).
Full Rust workspace (78 test binaries), clippy, lint, format and type checks.

**Tested in the lab (the real app, driven through its window; three containers on a virtual
school network, the v0.5.0 `.deb` install upgraded with a debug build of this branch).**
- Upgrade: `.pgpass` (0644) removed at first start, 10 open entries down to 0; a fresh
  install is private from its first run, and its first backup folder too.
- Window close on the server, 4 closes: PostgreSQL gone in under a second each time, cluster
  "shut down", log "stopped cleanly". Single-PC install: the same.
- Cable pulled from the server, 6 pulls (two clients watched on 3 of them): Reconnecting after 2.4 to 4.4 s,
  Offline after 13.5 to 15.6 s, Connected 1.1 to 2.1 s after it was plugged back.
- Offline with the cable out: student list 0.0 s, a profile 0.06 s, the voucher list 0.4 s
  (5 s each before); a save answered in 0.06 to 0.4 s.
- TESTING task 67: new student, edit, attendance gave 1, 2, 3 waiting, three lines in the
  panel; typing in the form and opening the edit form added nothing; Save twice stayed at 3.
  On reconnect all three arrived once (checked through the API).
- Payment of Rs 3,000 offline: provisional receipt `P-…`, the note on the ledger, the
  voucher list and the voucher page, the warning on a second payment with Rs 2,544.00
  offered and the button disabled until ticked. On reconnect the open ledger went from
  "unpaid + note" to "partial, Rs 1,000 paid" in one step (second run), and the provisional
  page said "Confirmed — receipt R2026-005895" with no banner.
- Hub (built from the v0.5.0 tag): badge and card changed in the same 0.1 s sample after
  Sync now, in step, with three records held at head office (a clash planted in the hub's
  database), and back.
- Dashboard "All sections marked" (39 of 39); a demo student's profile shows no `demo`
  field and keeps it after an edit; a new install says "No backup yet — run one now".

**Not tested here.** Windows: the access-list code and the window-close wait run in CI's
Windows tests and build, but no Windows PC was used by hand. A real cable on a real school
network (the lab cuts a virtual network). The release `.deb` of 0.5.1 (the lab ran a debug
build of the same source). The published hub image.

## Pilot readiness (after v0.5.1)

One branch and one pull request per stage, each merged when CI was green. The version stays
0.5.1 throughout; nothing was tagged.

**Read first: what main held when this run started.** main carried the 0.5.1 version number
and the tag `v0.5.1-alpha`, but not the fixes of 16 Nov (pull request 66: the offline payment
display, the world-readable `.pgpass`, the clean stop of the database and the rest). The tag
points at a commit that only changed version numbers. Stage 1 could not sensibly start
without those fixes (it asks for the same file permissions), so its branch began by merging
them; they reached main with stage 1. **The tag `v0.5.1-alpha` still does not contain them.**
See "Decisions" in the owner summary.

### 2026-11-25 — Stage 1: Security audit and fixes (branch `claude/kind-franklin-ac2vjh-s1-security`)

The full write-up is `docs/SECURITY.md` (threat model, sixteen findings, the review area by
area, remaining risks). `SECURITY.md` at the top says how to report a vulnerability.

- **Dependencies.** `cargo audit`, `cargo deny` (advisories, licences, sources; `deny.toml`)
  and `pnpm audit --audit-level high` run in a new CI job. Cleared: 20 Rust advisories
  (`calamine` 0.29 → 0.38, `rust_xlsxwriter` 0.80 → 0.104 which brings `zip` 9, `url`,
  `cookie`) and 2 critical JavaScript ones (`vitest` 3 → 4). Three advisories are set aside
  with written reasons (not reachable or not built).
- **Authentication.** Logins no longer tell real usernames from made-up ones (school, hub
  console, parent login); a password reset ends the user's sessions; users change their own
  password (user menu); a session ends seven days after sign-in at the latest.
- **Authorisation.** One table of all 387 routes and the permission each needs
  (`crates/api/src/authz.rs`), enforced before any handler reads the request and listed in
  `docs/permissions.md`. `tests/authz_matrix.rs` calls every route without a login and as
  each of the six roles (2,709 calls) and fails if code, document and behaviour disagree or
  a route is missing. It found three places stricter than the document (the report list for
  store keepers, `GET /users`, the school profile); none looser.
- **Hub.** Tenant and parent isolation were already tested and were read again. New: a
  limit of 60 attempts per address at each door that takes a secret, `NEXUS_TRUSTED_PROXIES`
  in the Compose file and both cloud templates, HSTS over HTTPS, `Permissions-Policy`,
  `Cross-Origin-Opener-Policy`.
- **Files.** The WebView's own folder (session token, drafts) was readable by other
  accounts on Linux: closed at every start. A log file now exists (`logs/madrasa.log`,
  owner-only, 5 MB) where the app's error screen said there was one.
- **Crypto.** Read, nothing to change: Argon2id for passwords and backup keys, AES-256-GCM
  with random nonces, X25519 for unattended backups, no key in the code.
- **Input.** All 177 run-time-built SQL statements read (a second reviewer): no user value
  reaches SQL text. Workbooks are measured before they are opened (zip bombs, a cell in the
  far corner). CSV exports write formula-looking text as text. PDFs: hostile names typeset
  as text on vouchers as well as reports. The school API answers only the app's own origins;
  the desktop WebView has a content security policy.

**Tested (automated).** New: `authz_matrix` (3 tests), `security` for the API (4) and the
hub (3), unit tests for the unknown-name lock, the dummy hash, the throttle, the proxy
header, the origin check, CSV cells, workbook guards (4), the WebView folders, the log file,
the voucher with hostile data; UI tests for the password dialog and for the return to the
login when a session is ended. Whole Rust workspace and
both front ends pass; `cargo audit`, `cargo deny check` and `pnpm audit --audit-level high`
pass locally.

**Tested in the lab** (the real app in its WebView, driven through its window, on the
school-server container from the v0.5.0 test, upgraded to a debug build of this branch):
- The content security policy is in force (a script added to the page did not run, `eval`
  is refused) and nothing the app does trips it: dashboard, a student, fees, reports,
  attendance, settings, Urdu (Noto Nastaliq loads), a voucher PDF. No violation was reported.
- `~/.local/share/org.quietbyte.madrasa` and its `localstorage` went from `drwxr-xr-x` to
  `drwx------` at the first start; the cache folder was made closed; 0 entries open to others.
- `logs/madrasa.log` is there, `-rw-------`, in a `drwx------` folder, with the start-up
  lines and no line mentioning a password or a token.
- The sign-in kept from 16 Nov (nine days old) was refused; the app showed the login.
- User menu → Change password: changed, "Password changed.", still signed in; the old
  password was then refused and the new one accepted (checked through the API, disclosed).
- Found there and fixed: when the server ended a session (the password changed from
  elsewhere) the open app stayed on its screen showing errors; it now returns to the login.
  That last fix is covered by a UI test, not by another lab run. The PDF's save dialog
  cannot be seen under automation; only that the request raised no error or violation.

**Not proven.** Windows by hand (the ACL code and the tests run in CI's Windows job only);
the content security policy in WebView2; that the far-corner workbook really stops a server
(read from the library's code, not reproduced); scoping inside a permission was not
re-audited (the module tests cover it). `docs/SECURITY.md` §5 lists fifteen remaining risks.

### 2026-11-25 — Stage 2: Automated GUI tests (branch `claude/kind-franklin-ac2vjh-s2-e2e`)

`scripts/e2e.sh` starts real servers on made-up data and drives the three front ends in a
real browser (Playwright, Chromium): 37 tests in `e2e/`, run on every pull request by the
new CI job *GUI tests*. Nothing is mocked except the desktop shell's four commands (which
address is the API at, which mode is this PC in): the pages, the API, the database, the
client proxy with its queue, the hub and the PDFs are the real ones.

What runs:

- a school server on a small demo school (60 students), also listening over TLS as on a
  school network; a client PC's proxy to it with the offline queue; the hub with the demo
  network and its console; the desktop and parent front ends from Vite.
- `madrasa-server` gained what this needed and nothing else: `MADRASA_LAN_BIND` (serve
  the TLS port without the desktop shell) and `madrasa-server proxy` (the client proxy on
  its own). Both are the code the desktop app already runs.

What is now checked by a machine instead of a person:

| Area | Tests |
| --- | --- |
| Login | wrong password in plain words; session kept over a reload; logged out stays out |
| Students | paging, search, profile tabs; a new student with a guardian is on the server |
| Fees | list in the school's currency, status filter; **voucher PDF downloaded and read: voucher number, student, and "Rs 8,064.00" as real text**; a payment from Collect issues a receipt and the server holds exactly that amount |
| Attendance | a correction on a submitted day survives a reload and is in the history; register and absentees open |
| Exams | reopen an approved sheet, a mark above the maximum is refused, save, submit, approve; **report card PDF downloaded and read: student, school, subjects, overall %, Pass/Fail** |
| Urdu | switch from the user menu: `dir="rtl"`, `lang="ur"`, Nastaliq loaded, sidebar on the right, kept over a reload; **no text cut off** on nine screens at 1024×768, 1366×768 and 1920×1080 (and English at 1024) |
| Light / dark | switch and "Follow system"; a screenshot of seven screens in each theme and language (kept as a CI artifact); **WCAG AA contrast measured on every text**; a printed voucher is dark on white even in the dark theme |
| Connection badge and offline | server PC: Connected, with its explanation; client PC: the school server is frozen (a pulled cable) → Reconnecting… → Offline; a payment taken while offline gets a provisional receipt and "1 waiting"; the server is thawed → Connected, nothing waiting, **the server holds the payment once** and the panel shows the provisional number replaced by the real one |
| Parent app at 390×844 | sign-in (plain-http address refused, wrong password, right password, sign out); attendance, results, fees, notices of a child; a message to the class teacher; the badge stays Connected for 40 s and goes Reconnecting… → Offline → Connected when the hub is cut off; Urdu at 390 and 360 wide with nothing cut off; light and dark contrast |
| Hub console | sign-in; schools list and a school's page; a report on screen, **downloaded as .xlsx and opened** (and as CSV); **escrow end to end**: set up, invite a school, the school joins from its Settings and leaves its key, a wrong passphrase releases nothing, the right one with a reason releases it, the activity log has it and the school is told at its next sync; Urdu and dark checked |

The cut-off check measures the drawn letters against the box that clips them (Nastaliq's
line box is much taller than its ink, so line boxes alone give false alarms), and has a test
of its own that plants a clipped label and expects to be told.

**Bugs these tests found, fixed in this stage:**

1. **Parent app: the connection badge turned to "Reconnecting…" after half a minute on any
   screen, and to "Offline" after that, with the hub working.** The app's own check of the
   hub (`/health`) was refused by the browser because the hub did not allow it from another
   origin, which is how the installed app always calls. The hub now allows it (test in
   `crates/nexus/tests/security.rs`; the 40-second GUI test above). This was in 0.5.0 and
   0.5.1; it was not seen before because the app had only been looked at for less than
   half a minute at a time.
2. **Urdu: letters were clipped** in the DEMO banner (top 1.5 px) and in every label
   shortened with an ellipsis (bottom 4 px, for example the search box). Fixed in
   `styles/index.css` and the banner.
3. **Contrast below WCAG AA**: amber status words ("Late", "Partial", "Draft") were 2.2:1 on
   their tint and 2.4:1 on white; green ones 4.1:1; grey secondary text 4.2 to 4.5:1 on the
   sidebar, table headings and tints; in the dark theme white on the blue and red buttons
   was 2.8 to 3.0:1. Fixed with tokens, not per screen: `--success-ink` and `--warning-ink`
   for text, `--muted` `#64748B` → `#5A6A82`, `--on-blue` / `--on-danger` for text on filled
   buttons, dark `--selection` a shade darker (spec §8.1 and CLAUDE.md updated). The brand
   green, amber and blue are unchanged as fills, dots and borders.
4. The parent app's development server did not serve the bundled fonts (403), so
   `pnpm dev:parent` showed fallback fonts. The built app was not affected.

Seen and left for stage 5 (wording and polish): the report card list shows the overall
percentage to two decimals and the PDF to one; the provisional receipt writes "PKR 500.00"
where the rest of the app writes "Rs 500.00"; Back from a receipt returns to an empty
Collect tab.

**Not proven by this stage** (it is a browser, not the installed program): the desktop
shell itself (window, tray, installer, the WebView on Windows), a real Android phone, real
printers, and Windows at all: the GUI tests run on Linux only. The 0.5.1 lab run on the
installed `.deb` remains the evidence for the shell.

### 2026-11-25 — Stage 3: Pilot onboarding tools (branch `claude/kind-franklin-ac2vjh-s3-onboarding`)

What a school needs on its first day: its old register in, a look at what is wrong, and a
way out with everything. The import engine of M1 was extended rather than replaced; the
user guide has a new section 1a (English and Urdu).

- **Import templates** for students, guardians, staff, the fee structure and opening
  balances. Each `.xlsx` has the records sheet, a **Read me** in English and **ہدایات** in
  Urdu (right to left): what the file is for, the rules, and every column with whether it is
  required, an example and its Urdu heading. A filled template always comes back whole: a
  heading that is a field's own label maps to that field (three student columns did not).
- **Two new imports.** *Guardians*: one row per guardian and child, by student number or
  legacy ID; a parent of several children stays one record. *Fee structure*: one row per
  class and fee head; missing heads are created; an amount already set is only replaced
  when the person chooses "update". Both undo like any other import. An accountant
  (`fees.manage`) can now open Import and sees only the fee structure enabled.
- **Dry-run report.** The check step now says in words what will happen: created, updated,
  skipped, cannot be imported; **why**, one line per reason with row numbers; **classes
  and sections that are not set up**; **likely duplicates** (the same name with the same
  father, or the same name and birthday, as a student on file or an earlier row). It
  downloads as a workbook. Nothing is written by checking or downloading, and Import now
  asks for a confirmation that repeats the four numbers.
- **Opening balances on the first vouchers.** See the bug below. After the fix: the
  balance is arrears on the student's first monthly voucher, in the ledger once, and never
  earns a late fee.
- **Data health** page (button on the Import page): eleven checks, each with why it
  matters, a count, the first records and a link to fix them: students without a section,
  in two sections, without a guardian; duplicate names; doubtful dates of birth; duplicate
  roll numbers; guardians without a phone; one phone under several names; classes without a
  fee structure; vouchers without a fee head; sections without a class teacher.
- **Export everything** (Backup page): the whole school as one workbook, readable sheets
  first, then every other table as stored; no password hashes, sessions, keys or tokens;
  needs `backup.manage`; each export is in the audit log.

**Bugs found by the new tests, fixed in this stage:**

1. **An imported opening balance took the place of the student's first monthly voucher.**
   The opening voucher was billed to the first month of the year, and generating that
   month's vouchers skipped every student who had one, so their first month's fee was never
   billed. It is now billed to the month before the year starts. It also no longer earns a
   late fee (it was "due" on the day it was imported). In the product since M1; it only
   bites a school that imports balances and then generates the year's first month, which is
   exactly what a pilot school does.
2. **Every file the app downloaded was saved as "download"** (`download.xlsx`,
   `download.pdf`): the API did not let the app read the file name it sends. In the product
   since the first export; the browser tests of stage 2 had only looked at the extension.
3. Three columns of the students template did not map back to their own fields.

Tests: 7 unit tests of the new rules (`madrasa_core::imports`), 8 database tests
(`crates/api/tests/onboarding.rs`: templates read back sheet by sheet; the dry run and that
it writes nothing; guardians with siblings and undo; fee structure with new heads, update
and undo in two steps; an accountant's reach; the opening balance through voucher
generation, the ledger, the late fee and a payment; data health on a clean and on a messy
school; the full export checked cell by cell against the real password hashes and keys),
the route matrix now holds each import kind to its own permission, 5 UI tests, and 4
browser tests (template, guardian import with dry run and confirmation, data health, export).

**Not proven:** the templates were opened with a spreadsheet library, not with Excel or
LibreOffice by a person (how the Urdu sheet looks there is unseen). The Urdu of the
instructions and of the new screens is the developer's and is on the list for a native
reader. Export everything was run on small schools here; its speed and size on a large one
are measured in stage 4.

### 2026-11-26 — Stage 4: Reliability and performance (branch `claude/kind-franklin-ac2vjh-s4-reliability`)

Four things were asked: a load test at 5,000 students, a long-run test, backups that are
checked and say so when they fail, and an upgrade test from 0.4.1. Each is a script in
`scripts/` that anyone can run again (spec §19). The long-run test found the most serious
fault of this whole run; it is the first thing below.

**The fault that matters: work "saved" on a broken database connection could be lost.**
When a request is dropped at the very moment it opens a transaction (its client went away:
a closed window, a client PC switched off, the client proxy giving up on a slow read), the
database library (sqlx 0.9.0) gave the connection back to the pool with that transaction
still open. Whatever later requests saved on that connection, each on its own (a sign-in, a
payment), sat inside a transaction nobody would commit: the person was told it was saved,
and it was undone by the next unrelated rollback on that connection or lost at a restart.
It is in every version up to 0.5.1 and needs nothing unusual to happen, only bad timing; how
often it has happened at a tester's school cannot be known. Fixed twice over (ADR 0011):
every request now runs to its end whether or not its client is still there, and every
connection is cleared of any transaction when it comes back to the pool. Tests: the fault
shown on an unguarded pool and absent on Madrasa's (`crates/db/tests/pool.rs`); a request
whose client has gone is still carried out (verified to fail without the fix).

Two more of the same family, both found by the long-run test's habit of closing
connections in the middle of things:
- "Export everything" (stage 3, not in any release) opened its transaction by hand; an
  export abandoned half-way left the connection in a read-only transaction and every later
  request that got it failed. Now sqlx's own transaction; test added (fails on the old code).
- The headless server (`madrasa-server`, used by the tests and by a server without a
  window) shut its database before its school-network listener, so a client PC got "Something
  went wrong" during a shutdown instead of a closed door. The desktop app already stopped
  in the right order. Fixed.

**1. Load test** (`scripts/load-test.sh`, about ten minutes after the build). A made-up
school of 5,040 students in 144 sections, 1,680 guardians, 250 staff, three years of
records: 156,240 fee vouchers, 154,728 receipts, 80,784 attendance sheets with 2.8 million
entries, 443,520 marks; a 1.16 GB database (`scripts/load/seed.sql`, straight SQL, 2½
minutes). A release build of the server, the real front end in Chromium, the 23 main
screens opened three times each and timed from the click to the last answer.

| Promise | Before the fixes | After |
| --- | --- | --- |
| Every main screen opens in under 1 s | 22 of 23; Data health 1.2 s; Students and Teachers 0.9 s | all 23; slowest 0.78 s (defaulters, first opening), Data health 0.28 s, Students 0.11 s |
| Vouchers for the whole school in under 60 s | 11.6 s for 5,040 vouchers | 11.7 s |
| A backup in under 2 min | 11.8 s (84 MB file) | 7.1 s (85 MB file); its check takes another 86 s |
| After a day of 300 payments, the day's lists | not measured | collections 0.12 s, defaulters 0.17 s, dashboard 0.27 s |
| Export everything (no limit set) | 27 s, 112 MB workbook | 26 s |
| Server memory at the peak | **1.8 GB** (during the backup) | 0.33 GB during the backup and its check, 0.21 GB during the export |

What was slow and why:
- **The sections list asked the database two questions per section** (teacher's name, head
  count): 864 questions for three years of sections, on every screen with a class picker.
  Now two questions in all.
- **Data health read every voucher twice** to find vouchers without a fee head. Now two
  plain questions and a small index (migration 0033).
- **Defaulters read the whole voucher table from the disk** on the first opening of the
  day. An index on open vouchers (0033) makes it read three pages.
- **A backup held the whole database in memory**, uncompressed: 1.8 GB for this school.
  The dump now goes from the database into the compressor a few megabytes at a time
  (ADR 0010); the file format is the same.

The numbers are from one machine (4 cores, 15 GB of memory, a virtual disk) with the
database on the same machine. A school's server PC will differ; the test is there to be run
on one.

**2. Backups are checked, and a failure is an alert** (ADR 0010, migration 0032).
- After the file is written it is read back and compared, then its records are restored
  into a temporary database and **every table is counted** against the counts taken in the
  dump's own snapshot; the temporary database is removed whatever happens. The result is
  stored with the run and shown on the Backup page and in the run history. A scheduled
  backup counts as done after its check; "Back up now" answers when the file is written and
  the page then shows "Checking the backup…" until the result is in.
- A failed backup, or a failed check, is a red notice on the dashboard and the Backup page
  for everyone who can see the dashboard: the reason, the date of the last good backup,
  what to do. It stays until a backup succeeds and passes.
- Not proven by the check, and said so in the ADR and the guide: that the backup password
  opens the file. The file is sealed for the school's key and nothing on the computer can
  open it; only a restore proves that.

**3. Long-run test** (`scripts/soak-test.sh [minutes]`, driver `scripts/load/soak.mjs`). A
server with the bundled PostgreSQL, six people at a time doing the day's work through the
API (sign in, search, profiles and ledgers, fee payments, printed vouchers, attendance,
reports), half of them through two client PCs' proxies that are switched off and on every
half minute or so (half of the time by killing them), people who close the window in the
middle of a download, people who never sign out, a backup with its check and an export every
quarter of an hour, and the school server itself restarted three times, once by a power cut.
It fails if a request fails while every machine it went through was up, if the server's
memory, open files or database processes grow, if a database process is left behind after
a stop, or if a client still holds unsent changes at the end.

Results so far:
- **Five-minute run, bundled database: passed.** 4,679 requests, none failed while its
  machines were up; 4 backups made and checked, 4 exports; client PCs switched off and on 6
  times; after each of the three clean stops 0 database processes were left; after the
  power cut the 6 orphaned database processes were cleared by the next start, which ended
  with one database server; both clients' queues empty at the end.
- **Eight-hour run: started 2026-11-26 06:01 UTC on this stage's build; it did not finish.**
  The cloud machine was restarted under it after 5 h 53 min. 303,824 requests, none
  failed, but the server's memory was not flat. The figures are in the close-out entry
  (stage 6). A first attempt at 05:32 is void: the build machine's disk filled up after
  eleven minutes and killed the test driver.
- In CI: six minutes on every push (the same checks; growth of memory is judged only from
  30 minutes up, a shorter run cannot tell).

**4. Upgrade from 0.4.1** (`scripts/upgrade-test.sh`, in CI).

The 0.4.1 server is built from its tag, sets up the demo school, and a person's work is
added through its API (a new student, a fee payment, an attendance sheet, a backup). This
build then starts on the same database and data folder. Result: **database steps 28 → 33;
88 tables, 31,500 rows, all still there with the same values**; the student, the receipt,
the attendance mark, a fee ledger and the defaulters list read the same through the new
API; the administrator's password signs in; a new backup is made and checked.
- The comparison is row by row on the columns the old version had; new columns and tables
  are fine. Left out, with the reason in the script: sign-ins (they end with a restart by
  design) and the values of settings (compared by key).
- **A backup made by 0.4.1 cannot be restored by this build** ("This backup was made with a
  different version of Madrasa; update the app to the version that made it before
  restoring"). That is the rule since M1 (spec §5.8) and the test only checks that it is
  said in words and changes nothing. It is in the decisions for the owner: after an
  upgrade the old backups need the old installer.
- The first run of the test "found" 17 changed vouchers. It was the daily late-fee pass,
  which a server makes soon after it starts and which the old server had not yet made; the
  test now makes it on the old version first. Not a fault.

**CI:** a new job, *Reliability (upgrade from 0.4.1, short long-run test)*: the upgrade test
and six minutes of the long-run test with the bundled database on every push. The 0.4.1
build is cached. The load test is not in CI (ten minutes, and timings on shared runners
would only make noise); it is a script to run before a release, and TESTING.md will say so.

Tests added: the two for the lost-work fault and the abandoned export (above); database tests for the check (verified; counts wrong; contents cut short, as
records and as a compressed stream; a table missing; the file changed on the disk; the file
gone), for a failed backup staying reported until the next good one, for a dump written in
many small records and restored, for the rewritten voucher check and section counts, and
for an export abandoned half-way; UI tests for the alert on the Backup page and the
dashboard, the check line, the "checking" state and the run history; two browser tests
(`e2e/desktop/10-backup.spec.ts`).

**Not proven:**
- Eight hours without memory growth: the run was cut at 5 h 53 min and memory rose in it
  (see above and the close-out entry).
- The load test's timings are from one machine: 4 cores, 15 GB of memory, a virtual disk,
  the database on the same machine. Not run on a school's PC, and not on Windows.
- The long-run test drives the API, not the screens, and the headless server, not the
  desktop app's window (the app shares the code that matters here, but its own start and
  stop were last proven in the v0.5.1 lab, not here).
- The upgrade test starts from the 0.4.1 *server built from its tag*, not from the 0.4.1
  installer, and upgrades the small demo school. Upgrades from 0.5.0 and 0.5.1 are not
  tested separately (their database steps are a subset of what 0.4.1 goes through).
- How often the lost-work fault happened in real use is unknown; nothing in a database
  can show it afterwards.
- The Urdu of the new backup strings is the developer's (list for a native reader, stage 5).

### 2026-11-26 — Stage 5: Polish from the test reports, accessibility (branch `claude/kind-franklin-ac2vjh-s5-polish`)

Two halves: the small things still open from the test reports, and whether Madrasa can be
used from the keyboard and with a screen reader, which had been claimed since M0 and never
tested.

**Open "minor" and "note" items.** The findings of the alpha test rounds were all closed in
their own fix rounds (v0.2.1, v0.3.1, 0.4.3, 0.5.1). What was still open were the three
things seen and put aside in stage 2 of this run, and a sweep of every empty state and of
the server's messages:

- **The report card list showed the overall percentage to two decimals and the PDF to one.**
  The list now rounds as the paper does: one decimal, a half to the even digit, which is
  how the server rounds (78.25 → 78.2 on both).
- **A receipt printed "PKR 500.00"** where the rest of the app writes "Rs 500.00". Receipts
  and provisional receipts now use the school's symbol, also for the balance line.
- **Back from a receipt returned to an empty Collect tab.** The student being worked on is
  now part of the address, so Back returns to their ledger. Before anything is typed the tab
  says what to type.
- **Empty states.** All 125 were read. Four said nothing useful (a card headed "Receipts"
  whose empty state said "Receipts"; "Nothing to show."): they now say what is missing and
  what to do.
- **Error messages.** All 171 of the server's refusals were read. Changed: a record that is
  not there ("student was not found.") now starts with a capital and says what to do; a
  fault on the server says what to try and whom to tell; a file that cannot be read says
  how to save it so that it can. The three messages that are the same everywhere (a server
  fault, no permission, signed out) are now said by the app in the person's language, not
  in the server's English.
- **Urdu.** No Urdu in Madrasa has ever been read by a native speaker; that had not been
  written down anywhere. `docs/urdu-review.md` says where all of it is (about 2,590 screen
  strings, 300 on printed reports, 150 in the import templates, the guide and the manual),
  what to read first, what was written in this run, and the word choices the developer was
  unsure of (for example "لاگ ان" and "سائن ان" are both in use; "واؤچر" or "چالان"). A
  scan found no string left in English by mistake. Nothing was "improved" by guessing.

Checked and left as they are: an import's work is kept for the app session only; a sibling
whose guardian's name is spelt differently gets a second guardian record (merging guardians
is not built); "Class" and "CNIC" are not renamed for other countries. These are for the
owner's list, not polish. O4, O6 and O7 of the v0.2.0 report and B6 of the v0.5.0 report are
named in no fix note; the reports themselves are not in the repository, so whether they
were closed under another name cannot be checked from here.

**Accessibility.** New browser tests (`e2e/desktop/11-accessibility.spec.ts`, helpers in
`e2e/support/a11y.ts`), in CI with the rest:

- **By machine (axe, WCAG 2.1 A and AA): every main screen and every tab on it**, the
  sign-in screen, the menus, search, Help and the payment dialog opened, the seven Standard
  modules, six screens in Urdu, the parent app's seven screens and the hub console's five.
  Found and fixed: the connection badge and the user menu were announced by a fixed label
  that hid what they show ("Offline · 3 waiting", the user's name); the menu's entries were
  menu items outside a menu; free beds on the hostel board were announced by a room number
  without the word on the button; links inside sentences were told apart by colour alone;
  three scrolling areas could not be reached from the keyboard (a student's attendance
  list, the parent app's screen, the hub console's page).
- **Keyboard.** The first Tab offers "Skip to content". Tab strips now move with the arrow
  keys, Home and End, mirrored in Urdu (one listener for all thirteen strips). Menus open
  with Enter, move with Up and Down and give the focus back on Esc. A dialog takes the
  focus, keeps Tab inside, and on Esc gives the focus back to the button that opened it:
  **this did not work for dialogs that open after asking the server or that focus a field
  of their own** (the payment dialog and others like it; the focus was dropped on the page).
- **Every form on the main screens**: 18 forms on 11 screens (student admission and edit
  also in Urdu), the payment dialog and the sign-in form are walked with Tab. Every control is reached, in the form's order, never jumping back up the
  page, each with a visible focus ring and a label or name. No fault found; the test now
  keeps it so.
- User guide, new section 20, "Using Madrasa from the keyboard" (English and Urdu).

Tests: unit tests for the percentage rounding, the three localised errors, the new wording
of a missing record and of a server fault; the browser tests above (nine new in the desktop
group, the scan added to the parent and console groups) and the fee test extended for the
receipt's wording and Back.

**Not proven:** nobody used a real screen reader (NVDA, Orca, TalkBack); the machine checks
find missing names and roles, not whether what is announced makes sense. Forms inside
dialogs other than the payment dialog, and the Standard modules' forms, were scanned by axe
but not walked with Tab. The parent app was not tried with a phone's keyboard or switch
access.

### 2026-11-26 — Stage 6: Close-out (branch `claude/kind-franklin-ac2vjh-s6-closeout`)

- **Manual.** All screenshots were made again from this build, in English and Urdu
  (139 in each, two of them new), and both PDFs typeset (103 pages in English, 106 in Urdu). New in the book: the import
  templates for guardians, fee structure and opening balances; the dry run and its report
  (new screenshot); Data health (new screenshot); the backup check, the red notice and
  Export everything; using Madrasa from the keyboard. One scene had to follow the user
  menu's fuller name from stage 5.
- **TESTING.md**, new section 12 "New since v0.5.1": tasks 82 to 107 for a person at a PC
  (passwords, import with the dry run, opening balances, Data health, Export everything, the
  checked backup and the failed one, larger schools, wording, keyboard, Urdu), the three
  scripts, and the rule about backups and versions.
- **The eight-hour long-run test.** **Cut short at 5 h 53 min; it has no verdict, and what it
  showed about memory is not a pass.** Started 2026-11-26 06:01 UTC on the stage 4 build
  (its first commit: without the end marker of the dump and without stage 5). At 11:55 UTC
  the cloud machine this work runs on was restarted by its host and took the test with it:
  the driver never reached its end-of-run checks and wrote no result file. What follows is
  read from the samples it wrote every minute (353 of them) and its log.
  - **Requests: 303,824, none failed** while every machine they went through was up. Six
    people at a time, the two client PCs switched off and on throughout, a backup with its
    check and an export every quarter of an hour (the backup folder held the newest three,
    the last of 11:47).
  - **Restarts:** a clean stop at 08:01 and a power cut at 10:01, both as planned; after the
    power cut the next start found the orphaned database, stopped it and went on with one
    database server. The third restart (12:01) and the final stop were never reached.
  - **Open files and database processes: flat.** Open files 24 to 26 at the middle of each
    stretch between restarts (short peaks to 180 during downloads); database processes 14,
    between 12 and 16 throughout.
  - **Memory of the school server: not flat.** Per stretch between restarts (proportional
    set size, one sample a minute):

    | Stretch | At start | Middle | At end | Trend after warm-up | The script's own rule |
    | --- | --- | --- | --- | --- | --- |
    | 06:02 to 08:01 | 424 MB | 421 MB | 428 MB | +16 MB an hour | within (25 MB of 84 allowed) |
    | 08:02 to 10:01 | 181 MB | 235 MB | 241 MB | +20 MB an hour, flattening: +6 MB in the last 40 minutes | within (32 MB of 47 allowed) |
    | 10:02 to 11:54 | 203 MB | 265 MB | 286 MB | +36 MB an hour, still rising when the run was cut | **over** (54 MB against 53 allowed) |

    So the promise "no memory growth" is **not shown**, and on the third stretch the
    script's rule would have said "grew". What it is, is not established. One look at the
    live process at 11:45 (290 MB resident): 3 MB in the program's main heap, 247 MB in
    twelve of the C library's per-thread memory pools, 40 MB of program files. Memory held
    in those pools and not handed back is a known habit of that allocator and would level
    off; the first stretch, which sat at 400 to 430 MB from its first minute to its last,
    fits that. A real leak is not ruled out by any of this. The database's own memory rose
    too (about 200 MB to 265 MB over the run), while the database itself grew with the
    work done.
  - **Not checked at all in this run** because it never ended: that no database process is
    left after the last stop, that both clients' queues were empty, the memory verdict of
    the script itself. The five-minute run of stage 4 and the six-minute run in CI do check
    the first two on every push, and pass.
  - It was not started again: eight more hours on a machine that has just shown it does
    not stay up that long would prove nothing more. It needs a machine that stays on
    (decision 12 below).
- **CI.** Two jobs were re-run in the whole run, once each, both for `apt-get` in the Linux
  desktop build: in stage 5 it hung for an hour (cancelled, passed on the second go; the
  same commit's other run had built it without trouble), and in stage 6 it got a 404 for
  one package from Ubuntu's security mirror (passed on the second go).
- The summary below.

## Summary for the owner — Pilot readiness

Six stages, six pull requests (67 to 72), each merged on a green CI. The version is still
0.5.1 and nothing was tagged or released. This is what a pilot school would get from `main`
today, what it would not get from the `v0.5.1-alpha` download, and what only you can decide.

### What was done

| Stage | In one line | Pull request |
| --- | --- | --- |
| 1 Security | Sixteen findings fixed; every route (387 then) held to a written permission table by a test; dependency audit in CI; `docs/SECURITY.md` | 67 |
| 2 GUI tests | The three front ends driven in a real browser against real servers in CI; PDFs downloaded and read; Urdu, contrast and offline checked by machine | 68 |
| 3 Onboarding | Templates with instructions in two languages, a dry run that writes nothing, guardians and fee-structure imports, opening balances on the first voucher, Data health, Export everything | 69 |
| 4 Reliability | Load test at 5,040 students, long-run test, upgrade test from 0.4.1 (in CI), every backup checked by a restore, a red notice when a backup fails | 70 |
| 5 Polish, accessibility | Open wording items closed; keyboard and screen-reader checks on every main screen, in CI; the Urdu review list | 71 |
| 6 Close-out | Manual made again, TESTING.md, this summary | 72 |

**The faults that mattered**, all found by the new tests, none by reading:

1. **Work shown as saved could be lost** (stage 4). A request abandoned at the instant it
   opened a transaction left its database connection inside that transaction; what later
   requests saved on that connection was never committed. In every version up to 0.5.1.
   Fixed twice over, with tests (ADR 0011).
2. **An imported opening balance took the place of the student's first monthly voucher**, so
   that month's fee was never billed (stage 3). In the product since M1; it bites exactly
   the school that imports balances and then bills its first month.
3. **The parent app said "Offline" after half a minute with everything working** (stage 2).
   In 0.5.0 and 0.5.1.
4. **A backup needed 1.8 GB of memory** for a large school, and a backup that could not be
   restored would only have been found out on the day it was needed (stage 4). Backups are
   now streamed (0.33 GB) and each is restored into a temporary database and counted.
5. Smaller: every download was saved as "download"; three slow lists at 5,000 students;
   Urdu letters clipped and text below the contrast standard; a dialog that dropped the
   keyboard's focus; logins that told real usernames from invented ones; the WebView's
   folder readable by other accounts on Linux.

**What CI now runs on every pull request that it did not before:** dependency audit
(Rust and JavaScript), the route permission matrix, 53 browser tests of the three front
ends including accessibility, the upgrade from 0.4.1, and six minutes of the long-run test.

### What is not proven

Listed by how much it matters for a pilot.

1. **Windows, by a person.** Everything in this run was done on Linux. The Windows build and
   the Rust tests run in CI; nobody installed this build on Windows, pulled a USB drive out,
   closed the window, or looked at the data folder's permissions.
2. **The eight-hour run.** It ran 5 h 53 min of the 8 and was then killed by a restart
   of the cloud machine, so there is no eight-hour result. In that time: 303,824 requests,
   none failed; a clean restart and a power cut survived; open files and database processes
   flat. **The server's memory was not flat**: it rose by 16, 20 and 36 MB an hour in the
   three stretches between restarts and was still rising in the third when the run ended
   (203 MB to 286 MB in under two hours; the first stretch sat at about 420 MB throughout).
   Whether that is the allocator keeping memory it will reuse, which levels off, or a leak,
   is not established. The figures are in the stage 6 entry above. Until it is settled, a
   school server that is left on for weeks is the case to be careful with; at the worst
   rate seen, and under a load far heavier than a school office's, a server switched off
   every night would gain a few hundred megabytes in a day.
3. **A school's own PC.** The load test's figures (every screen under a second at 5,040
   students, vouchers in 12 s, backup in 7 s) are from a 4-core machine with 15 GB of memory
   and a virtual disk. A school's server PC may be much slower. The script is there to run
   on one.
4. **Urdu.** No Urdu string has been read by a native speaker (`docs/urdu-review.md`).
5. **A real screen reader.** The accessibility checks are a machine's: names, roles, order,
   focus. Nobody listened to the app.
6. **The installed program.** The browser tests drive the front ends, not the desktop shell
   (window, tray, installer). The last evidence for the shell is the v0.5.1 lab run of
   16 November; the stage 1 lab run checked the security changes in the real window.
7. **The import templates in Excel.** They were opened with a spreadsheet library, not by a
   person in Excel or LibreOffice; how the Urdu sheet looks there is unseen.
8. **Upgrades from an installer.** The upgrade test starts from the 0.4.1 server built from
   its tag, with the small demo school.
9. **How often fault 1 has already happened** at a tester's school. Nothing in a database
   can show it afterwards.
10. **Real phones, printers, a real school network cable**: as before this run.
11. **Fifteen remaining security risks** are written down in `docs/SECURITY.md` §5; the ones
    a pilot should know are: set the school up before the PC is on the school's network;
    use disk encryption on school PCs; anyone on the school network can lock an account for
    fifteen minutes.

### Decisions for you

1. **Make a release before any pilot, and stop handing out v0.5.1-alpha.** The tag
   `v0.5.1-alpha` points at a commit that only changed version numbers: it has neither the
   fixes of 16 November nor anything from this run, including the lost-work fault. `main`
   has all of it. I did not tag or change the version, as instructed. You decide the number
   (0.5.2 or 0.6.0) and when; `docs/RELEASING.md` has the steps.
2. **Tell the current testers** about fault 1? Anyone using 0.5.1 or earlier with client PCs
   could have lost a saved change without a trace. A short note with the new build would be
   honest.
3. **Who reads the Urdu**, and by when. Three word choices should be settled first because
   they are everywhere: "لاگ ان" or "سائن ان"; "واؤچر" or "چالان"; "ہیڈ آفس" or "صدر دفتر".
4. **Backups do not survive an upgrade.** A backup can only be restored by the version that
   made it (the rule since M1; the upgrade test now shows it in words). For a pilot this
   means: after each upgrade the old backups need the old installer. Choices: accept it and
   say so in the upgrade notes (TESTING.md now does); or have a later version upgrade an
   old backup while restoring it (real work, not started).
5. **Signing the installers.** Windows warns on every install and nothing proves a download
   is yours. A code-signing certificate costs money and needs an identity check.
6. **Turn on private vulnerability reporting** for the repository on GitHub (Settings →
   Security). `SECURITY.md` tells people to use it.
7. **The pilot school's hardware.** Decide a minimum (memory, disk free for the backup
   check, which needs about the size of the database) and run `scripts/load-test.sh` on one
   such PC before the pilot.
8. **A day of testing on Windows by a person**, with TESTING.md section 12 (tasks 82 to
   107), before the pilot. It is the largest gap.
9. **The database library's fault** (sqlx 0.9.0 leaves an abandoned `BEGIN` open) is worked
   around, with a test that will say when it is fixed upstream. Reporting it to the
   library's authors is a public post under the project's name; I have not done it. Say if
   you want it written up.
10. **Small things I left because they are choices, not polish:** a sibling whose guardian's
    name is spelt differently gets a second guardian record (merging guardians is not
    built); "Class" and "CNIC" are not renamed for other countries; an import's work is lost
    if the app is closed before it is confirmed; hub console users cannot change their own
    password. And two I could not check: items O4, O6, O7 of the v0.2.0 report and B6 of the
    v0.5.0 report appear in no fix note, and the reports are not in the repository.
11. Earlier owner decisions (parent app signing key, forgotten passwords, attendance per
    period and the rest) are unchanged and are in the summaries below.
12. **The server's memory over a long day** (not proven, item 2). It needs a machine that
    stays on, which this cloud session is not. Two runs would settle it, each a single
    command: `scripts/soak-test.sh 1440` for 24 hours, and the same with the environment
    variable `MALLOC_ARENA_MAX=2` set, which caps the allocator's pools. If memory levels
    off in the first, nothing needs doing. If it only levels off in the second, the fix is
    to cap the pools or change the allocator in the server (a small change; I have not made
    it, because I have not shown it is the cause). If it grows in both, there is a leak to
    find before a pilot school leaves its server on for weeks. Say if you want me to do
    this in a later session, on a machine of yours or in CI as a nightly job.

## Pre-pilot fixes (after v0.6.0-alpha)

### 2026-11-27 — Seven items before the pilot (branch `claude/kind-franklin-ac2vjh-prepilot`)

One branch, one pull request. The version stays 0.6.0 and nothing is tagged. No migration:
the database is as v0.6.0 left it.

**1. Head office console: passwords.**
- Every console user, whatever their permissions (also none), changes their own password:
  a lock button at the top of every console page opens the same dialog the school app
  uses. New route `POST /auth/password` on the hub with the school login's rules: the
  current password is asked for; the new one must have 10 characters and differ; a wrong
  current password counts as a failed login, and after five the account is locked for
  fifteen minutes (also for signing in); the session it was changed from stays, every other
  session of the user ends; the audit log says `password_changed`, never a hash.
- An administrator resets **another** user's password (Users → Edit), which signs that
  user out everywhere and clears a lock (`password_reset` in the log).
- Changed on the way: until now `POST /users/{id}/password` let anyone set their **own**
  password without the current one (the console never offered it to a non-administrator,
  but the route did). It now refuses one's own id, administrators included, and says where
  to go. An administrator's own row in Users shows no password box.

**2. An import survives closing the app.** The server keeps nothing between the steps of an
import, so what was lost was all in the app. From the moment a file is read until the import
is confirmed, the app now keeps the file as read, the matched columns, the choices and the
corrected rows on that PC, one per person, sealed exactly like a form draft (AES-GCM under
the draft key that cannot be read out of the app). Opening Import again shows what was
started and offers **Continue the import you started on** (date) or **Discard it**.
Decisions inside it:
- **The check is run again, not remembered.** If the import had been checked, continuing
  runs the dry run again on the kept rows before showing the Check step: the school's
  records may have changed while the app was closed, and a remembered "will be created"
  could be wrong. If the check cannot be made (server away), the person lands on the
  Columns step with everything still kept.
- **In IndexedDB, not `localStorage`.** A sheet of 5,000 rows is bigger than a browser lets
  a page keep in `localStorage`, where the form drafts are. Same key, same sealing, another
  store. Where it cannot be kept, the page says so in words instead of promising.
- Kept 0.4 s after each change and at once when the page is left; a discard never overtakes
  a save that is under way. Removed when the import is confirmed, discarded or started
  over. Not offered to another person at the same PC, and not on another PC.

**3. The "Parents — Coming soon" sidebar entry is gone**, with its route, its label and the
feature flag `parents_portal` (it gated nothing else; the API's list of features for the
Nexus edition is one entry shorter). The Parent app area is what a school uses.

**4. `CLAUDE.md`'s folder layout** lists what exists: both apps, the console inside the
desktop app's source, the six crates, `assets/brand`, `deploy/nexus`, `e2e`, `scripts`, and
the folders under `docs`.

**5. The sqlx report: written, and not needed.** `docs/upstream/sqlx-abandoned-begin.md` has
a 40-line program that shows the fault on its own, what is expected, what happens, why (the
lines in sqlx), our workaround and the test that notices a fix. Writing it I found that
**sqlx 0.9.1, released 2026-11-17, already fixes it** (their pull request 4394): the same
program gives the wrong answers on 0.9.0 and the right ones on 0.9.1, three runs each, here.
So there is nothing to post. Two things for the owner are in the file: Madrasa is still on
0.9.0 (behind the workaround, so nothing is at risk) and should move to 0.9.1, at which
point `without_the_guard_sqlx_leaves_the_transaction_open` will fail as designed; and
sqlx's new policy does not accept issues written by an AI agent, so anything reported there
in future has to be in a person's own words. Nothing was posted anywhere.

**6. Urdu terms.** Every use was listed first (`docs/urdu-review.md`, "Terms settled by the
owner") and then switched:
- "سائن ان" → "لاگ ان": 5 uses (3 console strings, 1 app string, 1 manual passage).
- "واؤچر" → "چالان": 103 uses (39 strings on screen, of which 6 in the parent app; 13 in
  printed reports; 4 in the instructions sheet of two import templates; 22 in the manual;
  25 in the Urdu user guide).
- "صدر دفتر" → "ہیڈ آفس": nothing to switch. The product never said "صدر دفتر"; it was a
  suggestion in the review list. "ہیڈ آفس" stays.
- With them, for consistency: "سائن آؤٹ" → "لاگ آؤٹ" (1), "واؤچروں" → "چالانوں", and the
  English-style plural "واؤچرز" → "چالان". The user guide was not in the list given and was
  switched too, because it describes the same screens.
- No column heading that an import recognises used the old word, so sheets already filled
  in are read as before.
- All 278 manual screenshots were made again (139 in each language); 99 files differ. Two
  were looked at: the Urdu fee page says چالان on its tab, button, column and search box;
  the console's top bar shows the lock button. The manual gained two tips (the kept import,
  console passwords).
- Not judged: whether "چالان" reads right in each sentence. The word was swapped; the
  sentences were not rewritten. That is a native reader's call, and TESTING.md asks for it.

**7. TESTING.md**: tasks 108 to 116 at the end of "New since v0.5.1", under "Added after
v0.6.0-alpha (on `main` only)"; the section's first lines now say that tasks 82 to 107 are in
v0.6.0-alpha. Also updated: spec (§3 modules, §5 imports, §16 hub routes),
`docs/permissions.md`, `docs/nexus/deploy.md`, both user guides, the manual.

**Tests.** New: two hub tests (own password: the three rules, the change, sessions, the
audit rows; wrong current passwords sharing the count with failed logins, the lock and its
length, the administrator's reset clearing it), and the existing permission test rewritten
for the stricter reset route; two console tests (a user without any permission changes
their password; an administrator resets another's and has no box for their own); five
tests of the kept import's store (round trip, sealed text holds no name, a changed or
foreign file is refused whole, discard after save, nothing kept when it cannot be); eight of
the Import page (no offer when there is none; offered with its date and continued at the
columns; corrections kept and the check run again; staying at the columns when the check
fails; discard; nothing kept after confirming; not offered to another person; saying so
when it cannot be kept); the shell test for the removed entry; two browser tests in
Chromium against real servers (the console's passwords end to end; an import closed
unconfirmed, the stored text read back from IndexedDB and searched for the names, continued
with its correction, closed again, discarded).

Run here on the final state, all passing: `cargo fmt --check`, `cargo clippy -D warnings`,
591 Rust tests (437 outside the school API, 154 in it), 331 front-end unit tests (292
desktop and console, 39 parent app), lint, format and type checks, all 55 browser tests
(6.1 minutes), the manual's 278 screenshots and both PDFs (104 pages in English, 107 in
Urdu).

**Not proven.**
- The kept import **in the installed program**. It was run in the unit tests (jsdom, where
  there is no IndexedDB and the fallback store is used) and in Chromium in the browser
  tests (IndexedDB). The desktop app's own web views (WebView2 on Windows, WebKitGTK on
  Linux) were not driven. The form drafts already use the same key and sealing there (lab
  run of v0.5.0), which is a reason to expect it to work and not a test of it. TESTING.md
  tasks 111 to 113 ask a person to try it, also by killing the app.
- A power cut in the half second between a keystroke and its save loses that keystroke's
  correction, not the import.
- The console's password dialog and the Urdu were checked by machine only, as before.

**For the owner.**
1. **Move to sqlx 0.9.1** (above; not done here, it was not asked for and it changes a
   dependency under everything).
2. **TESTING.md and README still name the 0.5.1 installers** (`Madrasa_0.5.1_…`, the title
   "Testing Madrasa v0.5.1-alpha"); v0.6.0-alpha was tagged without them being updated. I
   corrected only the first lines of section 12. Say if you want the file brought to 0.6.0.
3. Three "Coming soon" entries remain in the sidebar: **HR** and **Campuses** (Standard and
   Nexus) and **Network** (Nexus). They were not in this list and are untouched.
4. Decisions 3, 9 and two parts of 10 of "Summary for the owner — Pilot readiness" above
   are settled by this change (the Urdu words, the sqlx report, the lost import, the
   console password). The others stand, the Windows day and the server's memory first.

## v0.6.1 (not tagged)

### 2026-11-27 — sqlx 0.9.1, the pool's workaround removed, docs and version to 0.6.1 (branch `claude/kind-franklin-ac2vjh-v061`)

The owner's answers to the two questions left by the pre-pilot fixes, in one pull request.
The version is 0.6.1 (`scripts/set-version.sh 0.6.1`); **no tag was made**. No migration.

**1. sqlx 0.9.0 → 0.9.1, and the workaround for its fault is gone.**
- `Cargo.toml` now asks for sqlx `0.9.1` as the least version; `Cargo.lock` moved the seven
  sqlx crates and nothing else (one new entry, `objc2-system-configuration`, comes in with
  them and is only built on Apple systems).
- **The detection test did its job.** With 0.9.1 and the workaround still in place,
  `without_the_guard_sqlx_leaves_the_transaction_open` failed with "sqlx no longer leaves an
  abandoned BEGIN open: madrasa_db::pool_options may drop its guard".
- **Removed:** `madrasa_db::pool_options` and its `BEGIN; ROLLBACK` on every connection
  given back. The school server, the hub and the tests open plain sqlx pools again: one
  exchange with the database less on every request.
- **Kept on purpose:** `to_completion` (every request runs to its end). It was the other
  half of ADR 0011's answer, but it is not a workaround for sqlx: it is what stops a request
  from being dropped between two steps that are not in one transaction. ADR 0011 has an
  update that withdraws decision 2 and keeps 1 and 3.
- **The test stays as a regression check** (`crates/db/tests/pool.rs`):
  `a_begin_abandoned_half_way_never_leaves_a_transaction_open` abandons 150 starts on a plain
  pool and requires that none leaves a connection inside a transaction, that 40 rows saved
  afterwards are seen by another connection, and that at least 10 of the starts really were
  dropped between `BEGIN` going out and its answer (so it cannot pass by no longer abandoning
  anything). `the_check_sees_a_transaction_left_open` shows that its way of looking does see
  one.
- **Shown to have teeth.** The regression check was run once against sqlx 0.9.0 with the
  guard already removed: it **failed**, 29 of 150 connections came back inside a
  transaction. Against 0.9.1 it passed, three runs. Then 0.9.1 was put back.

**2. TESTING.md and README are for v0.6.1-alpha.** Title, the install table and every
installer name (8), the hub image tag (2), README's status line and its `apt` line. The
sections are by release now: 12 "New in v0.6.0-alpha" (tasks 82 to 107), 13 "New in
v0.6.1-alpha" (108 to 116, and "Under the hood": what to watch for after the sqlx change),
14 "For the person who installs", 15 "Report a problem". Corrected on the way:
- Task 114 pointed at "section 9" for joining a network; it is sections 7 and 8. My mistake
  in the previous change.
- "A backup can only be restored by the version that made it" was too strong: Madrasa
  compares the database's layout (its list of migrations), not the version number. v0.6.1
  adds no migration, so v0.6.0 backups stay usable. TESTING.md says so, and says that a
  real v0.6.0 backup file has not been restored on v0.6.1 by us.

**3. Version 0.6.1** in the seven files `scripts/set-version.sh` names.

**Tests.** Run here, all passing: `cargo fmt --check`, `cargo clippy -D warnings`, 591 Rust
tests on sqlx 0.9.1 without the guard (437 outside the school API, 154 in it; the count is
unchanged because the two pool tests replaced two), the regression check again after the
version bump, and all 55 browser tests against servers built from this state (6.1 minutes).
The front end is untouched apart from the version in its `package.json` files. Left to CI,
which runs them on every push: the upgrade from 0.4.1, six minutes of the long-run test,
the Windows jobs, the installers and the hub image.

**Not proven.**
- A long run on this build. The six-minute long-run test in CI closes connections in the
  middle of requests and passed; the eight-hour run was never completed on any build
  (decision 12 of the pilot summary), and it is the test that found the fault in the first
  place. It should be the first thing run on a machine that stays on.
- sqlx 0.9.1 on Windows beyond what CI's Windows job runs (the Rust tests without a
  database, and the build).
- The upgrade from v0.6.0 to v0.6.1 with the installers, and a v0.6.0 backup restored on
  v0.6.1.

**For the owner.**
1. **Tag v0.6.1-alpha when you are ready**: `main` is at 0.6.1 and TESTING.md already speaks
   of v0.6.1-alpha, so until the tag exists TESTING.md names a download that is not there
   yet. `docs/RELEASING.md` has the steps; there are no release notes in `docs/releases/`
   for it (the last one there is v0.1.0-alpha).
2. The memory question (decision 12) is unchanged, and more worth settling now that the
   pool's guard is gone: the same 24-hour run answers both.

### 2026-12-04 — The 24-hour run: memory bounded, the server no longer freezes behind one long request (branch `claude/kind-franklin-ac2vjh-soak-fixes`)

**The owner's 24-hour long-run test** (`scripts/soak-test.sh 1440`, a real machine) settled
decision 12 of the pilot summary and found one thing more:

| | Result |
| --- | --- |
| Server memory, as built | +22 MB an hour, still rising |
| Server memory, started with `MALLOC_ARENA_MAX=2` | +4.7 MB an hour, flat between 152 and 184 MB |
| So | allocator arenas, not a leak |
| Requests | about 1.8 million; 16 failed while the school server was up: `POST /auth/login` and `/auth/logout` through a client PC, `503 server_unreachable`, "error sending request" |

The sqlx upgrade, TESTING.md and README for v0.6.1-alpha and the version 0.6.1 asked for
with this were already on `main` (the entry above). Still not tagged.

**A. Memory is bounded by default** (ADR 0012, new crate `crates/runtime`).
`madrasa-server`, the desktop app and `madrasa-nexus` bound glibc's allocator as the first
thing in `main`, before any thread exists, and log what they did. Chosen over mimalloc or
jemalloc because the cap on arenas is the exact setting the 24 hours measured, it adds no
code to what is shipped, and it changes nothing on Windows; the ADR has the table.
`MALLOC_ARENA_MAX` and `MALLOC_MMAP_THRESHOLD_` in the environment still win.
- **Two arenas.** Measured here, two half-hour runs side by side (cap;
  `MALLOC_ARENA_MAX=32`): memory 199 MB against 272 MB; allocator heaps 3 against 17;
  requests served 21,165 against 21,629.
- **Large blocks go back to the system, found while setting the CI limit.** With the arenas
  capped, two half-hour runs of the same build side by side measured +4.8 and +133.7 MB an
  hour, and memory sat anywhere between 143 and 265 MB in steps of 19 MB. The steps are
  password checks: Argon2 takes 19 MB for each, and glibc, after the first, keeps such
  blocks in an arena instead of handing them back (this is the "152 to 184 MB" of the
  24-hour run too). The servers now fix the size from which a block is taken from the
  system and handed back when freed at 4 MB. Three half-hour runs with that: +7.9, +6.3
  and +3.5 MB an hour, each resting at one level (167, 163 and 190 MB; why the third rests
  higher was not looked into, it did not move during the run). The third is the build as
  committed, under the CI job's limits: 25,427 requests, none failed, 2 allocator heaps.
- **Speed: no difference that can be measured**, release build, sixteen clients at once,
  three rounds each: the cap on arenas about 2,520 requests a second with and 2,480
  without; large blocks handed back about 2,560 with and 2,650 without, and sign-ins (the
  work that asks for the block) 146 to 161 a second with and 149 to 167 without, median
  23 to 26 ms either way. The rounds differ more than the settings.
- **What a short run can and cannot show.** Thirty minutes cannot see the 22 MB an hour of
  the 24-hour run: that is 9 MB in the minutes judged, and a healthy server's own settling
  is of that size. So the CI run asked for judges two things, and says so: memory may not
  rise by more than 40 MB an hour after warm-up (five times what a healthy run showed; a
  gross leak), and the server may not have more than 8 allocator heaps (the cap is in
  force: this is the check that fails if the cap is lost). The rise is the median of the
  slopes between all pairs of samples, so a sample that caught a password check or a backup
  in progress does not move it. New CI job *Memory*: thirty minutes of the long-run test
  without a restart. The six-minute run of *Reliability* checks the heaps too.

**B. The 16 refused requests.** The suspected cause, a connection the server had closed on
its keep-alive, **is ruled out**: the server had no keep-alive at all (a connection left
idle for 100 s was still answered). Looking further found what most likely did it:
- **The server froze for as long as one request did long work.** One of its threads waits
  at the doors; when it left to build an export or compress a backup, nobody took its
  place, and the server accepted no connection and answered nobody with its other threads
  idle. Measured on a test server under the long-run test's load: one new connection in a
  hundred took 1.1 to 1.8 s (a client PC gives up after 3), and in every such moment
  exactly one thread was busy, caught building the "Export everything" workbook or
  compressing. Fixed for all such work at once (ADR 0013, `madrasa_runtime::keep_attended`):
  answers slower than 0.3 s fell from 45 to 2 in two minutes, the slowest new connection
  from 1,759 ms to 379 ms.
- **A guess of mine that was wrong, and is not in the change:** that the password check at
  sign-in was what held the threads. Moving it off them changed nothing in the measurement
  and was taken out again.
- **What was asked for, done as well:** the client stops reusing a connection after 20 idle
  seconds (it was 90); the server now has a keep-alive, 120 s, so the client always lets go
  first; a request that failed before it was sent (no connection, a connection that took
  too long, a connection found closed) is sent once more, whatever the request. And a
  refusal now says what happened underneath instead of "error sending request".
- **Not proven: that the 16 failures are gone.** They were not reproduced as such. It needs
  the 24 hours again on the same machine.

**Tests.** Run here on the change as committed: `cargo fmt --check`; clippy with
warnings as errors over the workspace and over the desktop shell, with the Rust this
machine had (1.97) and with CI's (1.100.1); the whole Rust suite against PostgreSQL 16, 599
tests passed, none failed (one ignored as before, the timing test of a full year of data),
and the desktop shell's 6. New among them:
- `crates/runtime/tests/arenas.rs`, a program of its own because the bounds must be set
  before any thread exists: 2 arenas with the bound, 17 without, 4 with
  `MALLOC_ARENA_MAX=4`; of two 19 MB blocks taken one after the other the second comes
  from the system again with the bound (19 MB) and from an arena without (0 MB).
- `crates/runtime/tests/attended.rs`: a quick request is answered at once while another
  does 1.2 s of work; without the guard it waits for that work (this one tells us when a
  later tokio no longer needs the guard); nothing is started on a one-thread runtime.
- `crates/api/src/lan.rs`, seven tests behind a wire the test can cut: **a stale pooled
  connection reproduced** (a connection that died unseen is used again with the old idle
  time of 90 s and the request fails; with 20 s it is not used again and the request is
  answered); the server closes an idle connection and the client connects again; a request
  that failed before it was sent is sent once more; never a third time; a connection that
  took too long to make is tried once more; the client's idle time is at most half the
  server's keep-alive. Taking the retry out fails two of them, taking the server's timer
  out fails one.
- The long-run test, thirty minutes without a restart under the CI job's limits: passed,
  25,427 requests, none failed.

Not run here: the browser tests and the bundled PostgreSQL (its download is refused in this
session); CI runs both.

**Advisories published while this was in work** (the *Dependency audit* job turned red on
the first push; none is from this change, all are fixed in it rather than set aside):
- `calamine` 0.38, the reader of imported spreadsheets: crafted `.xls`, `.xlsb` or `.ods`
  files could crash it or make it take unbounded memory (RUSTSEC-2026-0628, high). Now
  0.39.0. It reads what a user uploads, so this one matters to a school.
- `curve25519-dalek` 4.1.3, under the key exchange of backups and of the hub's key escrow:
  an arithmetic fault in its AVX-512 code (RUSTSEC-2026-0620). Now 5.1.0, through
  `x25519-dalek` 3.0. The new version makes its one-time secret from the system's
  randomness itself (`EphemeralSecret::random()`); nothing else changed in our code. A new
  test holds the key exchange to the standard's own example (RFC 7748, section 6.1; the
  expected values checked against OpenSSL), which is what says a backup or deposit written
  before the upgrade still opens after it; the existing backup and escrow tests pass (the
  upgrade test from 0.4.1 runs in CI).
- Two packages used only while developing (not shipped): `cross-spawn` 7.0.6 under ESLint
  (command injection on Windows, critical) and `ws` 8.22.0 under jsdom (memory exhaustion,
  high). The lockfile now has 7.1.2 and 8.23.1; `pnpm audit --audit-level high` passes,
  and lint, the type check and the 331 front-end unit tests pass with them.

Also from the first push: CI's Rust (1.100.1) is newer than this machine's was and refuses
a call one of the new tests used (`fetch_update`, renamed); replaced by a few lines that
both accept. The Android build failed twice on Maven Central answering "too many
requests" (429) while Gradle fetched its libraries: nothing in the code, but not chance
either. The job downloaded Gradle and some hundreds of libraries afresh on every run. CI
now keeps them between runs (`actions/cache` on `~/.gradle`), so a run asks Maven Central
for nothing unless the libraries changed. Not yet seen to help: the first run after this
still downloads everything. The Release workflow builds the package the same way and is
not changed here: if it meets the same refusal, run it again.

**Two jobs that each failed once while this was in work, and what was behind them.**
Neither comes from this change; both had been waiting in `main` for their turn.
- *Reliability*, once in six runs: "client 1 still had 51 changes waiting". **A real
  fault, in the product.** A change that is being saved when the server is cut off leaves its key marked
  "running". The restarted server answered the client's next attempt "still being saved,
  try again shortly" for ten minutes before admitting it did not know, and a client PC
  sends its changes strictly in order: everything entered on that PC in those ten minutes
  waited behind the one change. The test cuts the server off under load, so now and then
  a change is in flight at that instant. Now the restarted server knows when it started
  (`AppState::started`, by the database's clock) and says "unknown, check whether it was saved" at the first attempt for
  any key older than that; the client lists that one change for a person and sends the
  rest. Reproduced before the fix in a test (`crates/api/tests/offline.rs`,
  `a_change_cut_short_by_a_server_stop_is_told_apart_at_once_after_the_restart`: it failed
  with "idempotency_in_progress", it passes now); a second new test there holds the server
  to the other half of the promise, that a change whose caller went away still finishes
  and its answer is kept (that one passed before and after). That this is what happened in
  the failed CI run is an inference: the run's logs could not be fetched from here. So the
  long-run test now prints what holds a queue that did not empty (the first change in
  line, how often it was tried, the server's last answer) and which changes a client
  listed for a person.
- *GUI tests*, once: the parent app's results screen showed "Mathematics Absent" for the
  first demo pupil, and the test wanted marks there. The demo school marks about 2% of
  papers absent, so now and then that paper is one of them. It now accepts either for
  Mathematics and asks for marks in the total row.

**The new *Memory* job failed once in its first eight runs, and not on memory.** Memory
and heaps were within their limits in all eight (-5.3, +1.3, +4.5, +7.9, +9.2, +16.8, +22.8
and +24.5 MB an hour against 40; 2 heaps, 1 in one run). What failed was a check the long-run test already
had and no half-hour run in CI had ever reached: "School server open files grew by about
29". **A fault of the test, made visible by this change.** It fitted a straight line
through the number of files the server had open at each sample. Watched on a running
server, second by second: its sockets stay at about 20, and everything above that is
"Export everything" at work, which writes each sheet to a temporary file (71 of them) and
lets them go when the workbook is built, two or three seconds later. So the number moves
between 20 and 300 within a minute, and over 24 minutes the line shows where the exports
fell: the eight CI runs gave "trends" of -50,
-21, -11, +21, +26, +27, +45 and +73 files an hour, and seven half-hour runs here from -30
to +136. The rule allowed about 20 files of growth over the stretch;
two of the fifteen runs were over it.
Open files are now judged with the server at rest: a descriptor that leaked is still open
when no export is at work, so the fewest open in the last third of the stretch are held
against the fewest in the first, and may be 10 more. In the eleven runs kept here the
server rested at 21 to 25 files in every third, never 4 apart within a run; with one
descriptor a minute added to those samples as a leak would, the thirds of every half-hour
run came 14 or more apart. The straight-line trend is still printed, no longer judged.
A half-hour run here under the job's settings with the new rule: passed; 25,227 requests,
none failed; memory +1.9 MB an hour; open files at rest 22, 22 and 23 in the three thirds,
while the straight line through all samples read +56 an hour, 22 files over the stretch,
which the old rule would have failed. (A ninth CI run, on the commit before this fix,
failed the old check the same way: +71 files an hour, memory +1.4 MB an hour, 2 heaps.)

**For the owner.**
1. **Run the 24 hours again** on the same machine with this build: no environment variable
   this time. Memory should stay flat by itself, and the 16 should be gone; if any remain,
   `failures.txt` now holds the cause.
2. **Long work still occupies a thread.** With the guard a backup or export holds up only
   itself; four at once would still fill the server. Moving that work off the request
   threads is the proper further step; say if you want it.
3. Windows: neither the memory rise nor the freeze has been measured there. The freeze
   guard runs on every system; the allocator cap is for Linux only.

## v0.6.2 (not tagged)

### 2026-12-25 — The second 24-hour run: long work out of the way of sign-ins and screens (branch `claude/kind-franklin-ac2vjh`)

**The owner's second 24-hour long-run test** (`scripts/soak-test.sh 1440`, a real machine,
v0.6.1 with the pull request of the entry above):

| | Result |
| --- | --- |
| Server memory | +3.6 MB an hour, flat: passed |
| Open files | passed |
| Data (queues, backups, database processes) | passed |
| Requests | 5 were not answered within two minutes ("operation was aborted"): 2 × `POST /auth/login`, `POST /auth/logout`, `GET /fees/defaulters`, `GET /attendance/sheet`, all between 18:09 and 18:11 UTC |
| Server log, those minutes | slow statements, among them the test restore of a backup: the foreign-key lookup (`SELECT tc.table_name AS child …`) and `DROP DATABASE IF EXISTS …` |
| Server log, otherwise | smaller bursts of slow statements every hour at :18 |

So decision 12 of the pilot summary stays settled (memory); none of the five is of the kind
of the first run's 16 (`503 server_unreachable`); and point 2 of "For the owner" above
("long work still occupies a thread; four at once would still fill the server") is what
happened. The
version is 0.6.2 (`scripts/set-version.sh 0.6.2`); **no tag was made**. No migration.
The decision record is ADR 0014; the spec is §19.1.

**What was found** (all of it measured here, on a development build and four processors,
against PostgreSQL 16):

- *The stall.* The long-run test's visitors ask for "Export everything" and close the
  window 5 to 155 ms later. Every one of those exports was carried out to its end for
  nobody (a request is carried out whether or not its client is there, ADR 0011): 632 of
  them in half an hour of a run here, by the audit log. Each held one of the eight
  database connections the requests have and built its workbook on a thread that answers
  requests; a backup compressed on those threads too; a sign-in checked its password
  there, holding a connection. The export grows with the school, so late in a day's run
  they overlap until every thread is building a workbook and every connection is taken.
  The check of a backup, with connections from the same pool and running flat out, was
  the last straw in the log rather than the cause by itself: a backup and its check alone
  on a small school kept every sign-in under half a second.
- *Reproduced.* A database the size the test's has after a day (310,000 audit rows,
  135 MB), six visitors, exports asked for and left, one backup with its check, two
  minutes. On the build that was tested: 37 of 68 sign-ins over 2 s, the slowest 29 s;
  signing out up to 21 s; the defaulters' list up to 30 s; `/health` (no database at all)
  up to 20 s; 77 slow statements in the server's log, the slowest 19 s.
- *"Every hour at :18."* Nothing in Madrasa runs hourly (backup: a look once a minute;
  late fees: daily; Nexus link: five minutes; the test's own backup and export: every
  quarter of an hour). What does come round was found in PostgreSQL's connection log: the
  pool replaced a connection after 30 minutes of life, and all eight are opened in the
  server's first seconds, so **all eight were replaced in the same half minute, every 30
  minutes from the server's start** (started 15:22:16; eight new connections 15:52:17 to
  15:52:55 and again 16:22:17 to 16:22:55), each preparing every statement afresh. On a
  server started at :18 that is :18 and :48. **That is half-hourly, not hourly: see "Not
  proven".**
- *The foreign-key lookup* of the log asked three `information_schema` views: 408 ms
  here, four times per backup and check.

**What was done**, by the numbers of the request:

1. **Backup verification at low priority.** Its own connections (a second pool of three
   for all background work, `crates/api/src/background.rs`); one check at a time; it feeds
   the test restore a megabyte at a time and after each piece lets a waiting backup or
   export go first, then rests as long as the piece took (two seconds at most), so the
   database, the disk and the processor are free at least half of the time (the throttle);
   its session in the temporary database runs with `synchronous_commit = off` and no
   parallel workers; its computing is on a thread of its own at low priority
   (`madrasa_runtime::apart`: nice 10 on Linux, below normal on Windows). **A backup, a
   check and an "Export everything" never work at the same moment**: one turn
   (`Background::turn`), in the order of asking. A check caught in the middle by a backup
   or an export stops where it is until that is over. A backup overtaken by a newer one
   before its check began is recorded `skipped` with the reason; the newest is checked.
   The foreign-key lookup reads `pg_constraint`: 1.4 ms, the same 250 pairs.
   PostgreSQL has no priority for a session, and the operating-system priority of the
   database's own process is deliberately left alone (it may be on another computer, and
   a slowed process holding a lock makes things worse): ADR 0014 says so.
2. **The request pool is for requests only.** Backups, checks, exports and the three
   timers (nightly backup, late fees, Nexus link) take no connection from it
   (`AppState::for_background`). "Export everything" and backups compute on their own
   threads (`madrasa-export`, `madrasa-backup`), and an export stops when the person who
   asked has gone (`ABANDONED_WHEN_LEFT`; it changes nothing, and its audit line is
   written when the workbook was delivered). A password is checked on a thread of its own
   with no connection held, as many at a time as there are processors.
3. **The half-hourly replacement of all connections at once is gone**: one connection at
   most every two minutes (`madrasa_db::retire_one_at_a_time`). Nothing hourly was found
   to move.
4. **The test**: `crates/api/tests/signin_during_check.rs`,
   `signing_in_stays_under_two_seconds_while_a_backup_is_checked`. A server with two
   request threads and 60,000 extra audit rows; a backup is made and its check runs;
   meanwhile exports are asked for and left, one export is waited for, and people sign in
   one after the other until the check has its verdict. Any sign-in over 2 s fails it.
   With this change: 61 sign-ins during a 26-second check, the slowest 0.56 s (0.37 s on
   the quiet server). **On the code before the change the same test fails**: the slowest
   sign-in 8.9 s, four of seven over 2 s.
5. This entry, and 0.6.2.

**The same two minutes after the change** (same machine, same database): 923 sign-ins, the
slowest 0.87 s, none over 2 s (median 0.54 s with six people signing in at once; 0.35 s
alone); signing out at most 58 ms; the defaulters' list at most 31 ms; `/health` at most
35 ms; no slow statement; 230 exports asked for and left, none carried out; the backup
written in 28 s instead of 63 s and verified 56 s after it was asked for.

**Also tested** (`crates/api/tests/background.rs`, `crates/db/tests/pool_lifetime.rs`, unit
tests in `background.rs`, `routes/auth.rs`, `crates/runtime/src/apart.rs`): a nightly backup
and its check run to "verified" while every request connection is taken; requests are
answered while every background connection and the turn are taken; "Back up now" and
"Export everything" wait for their turn and then both finish; a check does nothing while
another job has the turn (the temporary database does not grow); of three backups in a row
the newest is verified and the overtaken one is `skipped`; an export that was left stops,
frees the turn within moments and writes no audit line; pooled connections of one age are
replaced one at a time; forty sign-ins at once check their passwords a few at a time and
never on a request thread; work on a thread apart holds up nobody on a one-thread server,
stops when abandoned, and its thread is lowered while the caller's is not.
`cargo test --workspace` against PostgreSQL, with the desktop shell's own tests:
625 passed, none failed, 1 ignored (with Rust 1.101.0; 624 before the test of the
defaulters' order was added). `cargo clippy --all-targets -D warnings` clean with Rust 1.97, 1.100.1 and 1.101.0
(the last after the fix further down), and for the Windows target of `crates/runtime`
(type-checked here; it runs for the first time in CI).
The long-run test on this build, 12 minutes and then 6 (development build, outside
PostgreSQL, three restarts each, one a power cut): passed both times; 10,108 and 5,200
requests, none failed; 11 and 5 backups made and checked, the last one verified; answers
over 2 s: 10 and 6, **none of them signing in or out**; the slowest 3.5 s, a whole-school
export that was waited for. The second run lists them by kind: 4 × the export, 2 × one
voucher's PDF. (A PDF is still built on a thread that answers requests, and in a
development build one voucher takes over 2 s; since ADR 0013 that holds up its own
request only. Not changed here, and not measured in a release build.)
The sign-in test also passes with the test and PostgreSQL confined to two processors
(three runs: slowest sign-in 0.56, 0.76 and 0.50 s).

**The long-run test now reports** how many answers took over 2 s while every machine
involved was up, how many of those were signing in or out, and the slowest one (reported,
not judged: "Back up now" is answered when its file is written).

**Not proven.**
- **That the five requests were this and nothing else.** It is the fault that was
  reproduced, at many times that size, and it is gone here. Only another 24 hours on the
  same machine can say whether anything is left.
- **The hourly bursts at :18.** What was found is half-hourly. If the log really shows
  them only at :18 and never at :48, their cause is not in this change. Nothing in
  Madrasa is hourly. On the computer itself the usual hourly timer is `cron.hourly`, which
  Debian and Ubuntu run at 17 minutes past (`/etc/crontab`); `ls /etc/cron.hourly` and
  `systemctl list-timers` show what runs there. That computer could not be looked at from
  here.
- **Windows.** The low thread priority is set and checked there by a unit test in CI; the
  scenario itself was measured on Linux only.
- A pre-existing test (`crates/db/tests/pool.rs`, "only N of 150 starts were abandoned
  half-way") failed here several times while a long-run test and the measurements above
  kept all four processors busy, and passed 8 times of 8 on the quiet machine, 3 of 3 on
  the unchanged code under load, and in the whole-suite runs. The line that failed uses a
  plain pool and none of the code changed here; it measures microseconds and wants a
  machine that is not saturated. Left as it is; said here so that a failure of it in CI
  is not a surprise.

**CI was red on `main` before this change, on three things that are not its own.** All
three are fixed in the same pull request, because it cannot be green otherwise.
- *Dependency audit* (red on `main` since 2026-12-17). Three advisories of 2026-12-06 on
  `serde_json` 1.0.154 (RUSTSEC-2026-0649, -0650, -0659): `Cargo.lock` moves it to 1.0.157
  and nothing else. Behind that failure the job had never reached `pnpm audit`, which
  fails too: `vite` 7.3.7 (critical, the development server; GHSA-p4f5-76q4-ffq7),
  `es-toolkit` 1.53.0 through recharts (high) and `parse5` 8.0.1 through jsdom (high).
  `pnpm-lock.yaml` moves them to 7.3.8, 1.54.0 and 8.1.1 (with `entities` 9.0.0, which
  that parse5 asks for), all inside the ranges already asked for; the two `package.json`
  files now ask for vite `^7.3.8`. `cargo audit`, `cargo deny check` and
  `pnpm audit --audit-level high` pass here; lint, types, 331 front-end tests and the
  three builds pass with them. Dependabot has open pull requests for more than this;
  they are left to the owner.
- *Rust (Linux and Windows)*. CI takes the newest stable compiler, which became 1.101.0
  on 2026-12-22, and its clippy refuses a test module that is not the last thing in its
  file (`crates/core/src/sync/wire.rs`, untouched since Nexus alpha). The module moved to
  the end; nothing else changed in that file. Clippy with 1.101.0 is clean here for the
  workspace and both shells.
- *Reliability* (red on `main` on 2026-12-17: "the defaulters differs after the
  upgrade"; it passed on this pull request's first push, so it comes and goes). The defaulters list was ordered by days overdue and balance only, and in a
  class where nobody has paid the month everybody is equal in both; such students came
  in whatever order the database gave, and the upgrade test, which reads the list on
  0.4.1 and on this build and compares place by place, found two of them swapped. The
  list now goes on by student number (`crates/db/src/fees.rs`; a test in
  `crates/api/tests/fees.rs` with twelve equal students fails on the old query and passes
  now), and the upgrade test compares the defaulters student by student, since 0.4.1's
  order among equals cannot be fixed after the fact. Not run here: the upgrade test
  itself (it builds 0.4.1); its comparison was tried on two lists with equals swapped
  (refused before, accepted now) and with a changed balance (still refused).

**For the owner.**
1. **Run the 24 hours again** on the same machine with this build. The results now carry
   a line "Answers that took over 2 s …"; it should read 0 for signing in or out.
2. **Look for :48 in the old server log.** If the small bursts are at :18 and :48, they
   were the pool and are gone. If only at :18, please send `ls /etc/cron.hourly` and
   `systemctl list-timers --all` from that machine, and the log lines of one burst.
3. The check of a backup now takes about twice as long (it rests as long as it works).
   Nobody waits for it; say if the nightly one should run flat out instead.

## In-app updates (ADR 0015)

### 2026-12-28 — Stage 0: the plan

- Asked for: in-app updates for the desktop app (server and client PCs): signed packages
  from GitHub Releases, Settings → Updates, a verified backup before and migrations after
  with a way back, client PCs never ahead of their server, install from a file, the three
  kinds of install, and a notice in the hub's console. Plan first, then one pull request
  per stage.
- Done: `docs/adr/0015-in-app-updates.md` (what is decided and why) and
  `docs/TASKS-UPDATES.md` (the stages as a checklist). Nothing is built yet.
- Read before deciding, not assumed: the source of `tauri-plugin-updater` 2.14.1 (it can
  require the version inside the signature, and can rebuild an update from saved metadata,
  which is what "tonight" and "from a file" rest on); a signature made here with a
  throwaway key and `tauri signer sign --app-version`, to see the signed line; the
  project's releases as GitHub lists them (all pre-releases, so `releases/latest` finds
  none); how migrations, backups, the client's proxy and permissions work today.
- Decisions the owner may want to change, all in the ADR: a new permission
  `updates.manage` (Principal and Admin) rather than reusing `settings.manage`; a client
  PC newer than its server is refused, not only warned; "tonight" is 23:00 on the PC's
  clock; a `.deb` install is shown a download link, an apt repository is left for later;
  the package is not passed from the server to its clients over the LAN.
- For the owner, before a school can use it: make the signing key and add the two secrets
  and the public key (stage 1 writes the steps into `docs/RELEASING.md`). Until then a
  build says it cannot check for updates.
- CI was red on this pull request on one thing that is not its own: an advisory published
  on 2026-12-26 against `zbus` 5 (RUSTSEC-2026-0724; any local program on the same D-Bus
  can cut a program off from it; corrected only in zbus 6.9). `zbus` came in through
  `tauri-plugin-opener` alone, which the desktop shell loaded and nothing in the app ever
  called, and no 2.x release of that plugin takes zbus 6. The plugin is removed rather than
  the advisory ignored: `zbus` is no longer built into Madrasa (33 crates fewer in
  `Cargo.lock`). Tested: the shell builds and its tests pass, `cargo audit`, `cargo deny
  check` and `pnpm audit --audit-level high` pass. Stage 3 opens the release page with a
  command of its own, for our own links only.
- And once on a test that is not its own: one of the two "Rust (Windows)" runs of the same
  commit failed in the offline queue's tests. The test gave a queued change 500 ms of wall
  clock to show that nothing waits for a server known to be away; on Windows, keeping a
  change is a write that is waited for and a run of `icacls`, and a busy runner took
  longer. The test now asserts what it means (the server was not asked, after each
  request) and has no stopwatch.

### 2026-12-28 — Stage 1: signed packages, and refusing what is not ours

- Done:
  - The desktop shell loads `tauri-plugin-updater` 2.14.1. `tauri.conf.json` has
    `plugins.updater` with `requireSignedVersion` on and **an empty public key**: the owner
    commits theirs (`docs/RELEASING.md`). A build without one says it has no key and
    accepts nothing. The window has no permission to call the updater; only the shell does.
  - `crates/core/src/update.rs`: the rules, with no I/O. Versions are ordered by number
    alone (a label never decides); which releases an install is offered (a labelled install
    all published ones, a plain install only plain ones); the newest release that has a
    manifest; what a client PC may take given its server's version; the three kinds of
    install and their manifest names; the line a signature carries about itself.
  - `apps/desktop/src-tauri/src/update/package.rs`: a package is checked through the
    plugin against the built-in key, from a manifest entry or from a file with its `.sig`
    beside it, and only then is the signed line believed (which version, which file, which
    kind of install). Every refusal has its own name and message.
  - Release workflow: *Preflight* checks that the private key in the secrets is the pair
    of the committed public key, and that no published release carries the tag's number;
    each *Build* job signs its installers (`scripts/sign-update.sh`) and attaches the
    `.sig` files; a new job writes `latest.json` (`scripts/update-manifest.sh`) and
    attaches it. With no key set up the workflow builds as before and says so.
  - `docs/RELEASING.md`: making the key, the two secrets, committing the public key, what
    losing or leaking it means, changing it, the `.deb` and an apt repository later.
- Tested, all with keys made for the test and thrown away:
  - Refused, each with its own message: no signature (also an empty one, and text that is
    not a signature); signed with another key; one byte changed, cut short, or added to
    after signing; a genuine 0.6.1 package announced as 0.9.0; a signature without a
    version; the version edited inside the signature file; a good package for another kind
    of install; any package when the build has no key or something that is not a key.
    Accepted: a package signed with the built-in key. The same from a file: no `.sig`, an
    empty `.sig`, the file swapped after signing, another key's `.sig`.
  - Version rules: 13 tests (order by number, labels ignored, what is offered to whom, a
    client never past its server, manifest names, the signed line).
  - The release's own scripts: one test makes a key with the Tauri CLI, runs
    `check-update-key.sh`, `sign-update.sh` and `update-manifest.sh`, and has the app
    verify each package out of the manifest they wrote; an install with another key refuses
    it. CI runs it in the Linux Rust job (it is skipped, and says so, where the variable
    `MADRASA_TEST_RELEASE_SCRIPTS` is not set).
  - By hand here: `check-update-key.sh` with neither key, public only, private only, a
    pair that does not match, a wrong password, and junk in either place; the manifest
    script with a signature of another version, of another file, and none at all.
  - CI's desktop builds sign the real installers on Linux and Windows with a key made for
    the run, write the manifest, and on Linux verify each with `minisign` and see a changed
    one refused. (In an Ubuntu 24.04 container: 22.04, which the installers are built on
    for the sake of older systems, has no `minisign` package. The first run of this step
    failed on exactly that.)
  - On Windows the desktop crate's tests did not start at all (`STATUS_ENTRYPOINT_NOT_FOUND`):
    they now start a mock Tauri app, and a Windows program that does needs the manifest
    asking for version 6 of the common controls, which tauri-build gives to the app's
    binary only. `build.rs` now hands the manifest to the linker for every program of the
    crate (Tauri's own way for its tests), and CI checks that the built app still carries it.
- Not tested, and why: the Release workflow's new steps with the real key, which only the
  owner has; they run the same scripts CI runs, and the first manual run of the workflow
  after the key is set up is the check (`docs/RELEASING.md`, step 5).
- Found on the way: the newest release of the plugin's build helper (`tauri-plugin` 2.8)
  pulls Tauri 2.13 and new WebKitGTK bindings in with it. `Cargo.lock` holds the helper at
  2.7.2, the one that goes with the Tauri 2.12 in use, so this stage changes no version of
  anything already there. Moving to Tauri 2.13 is its own piece of work.
- Also: `.gitattributes` keeps `*.sh` with Unix line endings, because the signing scripts
  now run under Git Bash on the Windows runner.
- Left for the next stages: nothing in the app asks for updates yet. Stage 2 is the safety
  net (verified backup before, guarded migrations after, the way back).

### 2026-12-28 — Stage 2: the safety net

- Done:
  - **Every start that has migrations to run on a school's records now has a way back**
    (`crates/db/src/guard.rs`): a copy of the database is made inside PostgreSQL first,
    the migrations run, and the copy is let go only when the service is up, before it
    answers its first request. A migration that fails, a service that does not come up, or
    a start cut short (found at the next start, by the copy still being there): the
    half-migrated database is dropped and the copy takes its place. This is so for an
    update asked for through the app and for an installer run by hand alike, on the
    bundled database and on an external one.
  - The server binary and the desktop shell start in that order: records, service, "ready",
    and only then the timers (scheduled backup, late fees, head-office link) and the first
    request. Before, the timers started ahead of the listener.
  - **The journal** (`<data folder>/updates/journal.json`, `crates/api/src/updates/journal.rs`):
    who asked for which version and how, the backup made for it, how far it got, and how
    it ended, in words meant for a person. Written with a temporary file and a rename, so
    a cut never leaves half a journal.
  - **The backup before an update** (`POST /api/v1/updates/prepare`): made, waited for and
    checked; the update goes on only when the check says *verified*. A failed, skipped or
    missing check, a backup that could not be written, or a school whose backups still ask
    for the backup password each time: refused, with the reason, nothing changed.
  - Permission `updates.manage`: principal and administrators, in every edition. Migration
    0034 gives it to the built-in roles of schools that exist already, lets a backup run be
    recorded as `pre_update`, and lets the audit log hold `program_update`.
  - Routes `GET /updates/permit`, `GET`/`PUT /updates/settings` (the daily look for a new
    version, on by default), `POST /updates/prepare`: all `updates.manage`, in `authz.rs`
    and `docs/permissions.md`.
  - The audit log gets the attempt when it starts (who, from which version to which, which
    backup) and its outcome once a service is up to write it (done, put back and why, cut
    short, backup refused), whichever version that service is.
  - A start that could not update says so in the window in the journal's words instead of
    "see the log file".
- Tested:
  - The guard, 11 tests (`crates/db/tests/guard.rs`): a failing migration and a start cut
    half-way each leave **layout, rows and counts exactly as before** (compared column by
    column and row by row); a cut during the putting-back is finished by the next start;
    a copy that was let go is never put back; no copy, no migration; an account that may
    not create databases; no password in any message.
  - The journal, 19 tests: each point an update can be cut at, and what the next start
    (new program or previous one) makes of it. The previous program serving is never
    written down as "done".
  - The API, 8 tests (`crates/api/tests/updates.rs`): only principal and administrators
    (accountant, teacher and nobody-signed-in refused on all four routes, and a refused
    person starts no backup); the backup is checked before the answer comes; with the
    backup folder gone the update does not start and the audit log says why; a failed
    migration after a prepared update puts the records back, says so plainly, and the
    previous program starts on them and records the outcome once; a good update keeps its
    copy until "ready"; a service that does not come up gives the records back; a start
    cut short; an installer run by hand with no journal.
  - Migration 0034, 2 tests: an existing school's principal and administrators get the
    permission and nobody else does (not a role the school made itself); a new school has
    it from the start and the migration adds nothing twice; `pre_update` accepted and an
    invented trigger refused.
  - **On the bundled database**, the one an all-in-one install uses
    (`crates/api/tests/embedded.rs`): a newer program whose migration fails is refused, the
    bundled server is stopped again and not left running, this version starts on the
    records as before; a newer program whose migrations go through keeps its copy until
    "ready". Run here as a user that is not root, and by CI on Linux and Windows.
  - `scripts/upgrade-test.sh` (0.4.1 to this build, CI's Reliability job) now also checks
    that no copy is left behind, and that the journal and the audit log say "done".
  - The whole API suite and the database suite pass with these changes.
- Not done in this stage, on purpose: putting the old **program** back (stage 3, with the
  installer). Until then a new program whose migration fails leaves the records as they
  were and says so at every start, and the previous installer has to be run by hand.
- Different from the plan, and why:
  - The copy is let go when the service is up and **before** it answers anything, not
    after its first answer: a change taken in between would be lost if the copy were put
    back afterwards.
  - There is no roles screen in the desktop app to add the permission to; the permission
    is in the list the backend enforces and in `docs/permissions.md`.
  - An external database whose account may not create databases is migrated without a
    copy, with a warning in the log (as the plan says for an installer run by hand).
    The in-app update's refusal in that case belongs to stage 3, where the shell asks.

### 2026-12-28 — Stage 3: Settings → Updates

- Done:
  - **Settings → Updates** (principal and administrators; nobody else sees the card): this
    PC's version and how it was installed, the last look and what it found, **Check now**,
    the school's daily look (a checkbox, on by default), and when a newer version is there
    its date and release notes in a dialog with **Install now**, **Tonight at 11 pm** and
    **Later**. Tonight downloads and verifies the package at once, so the night needs no
    internet; it runs between 23:00 and 05:00 on this PC's clock and only if Madrasa is
    open. A night that was missed is not made up in the school day: the person is told and
    asked again. Later is quiet until the next look finds the update again.
  - **A line in the app's frame** tells everyone that a new version is waiting or how the
    last update ended; only those who may install get the link to Settings → Updates.
  - **Install from file**: looks on removable drives and in Downloads for a Madrasa
    installer with its `.sig` beside it, reads the version from the signed part, and from
    there it is the same path as an update fetched from the release.
  - **The shell does the work** (`apps/desktop/src-tauri/src/update/`): `flow.rs` (the
    order of things and every refusal), `state.rs` (what waits, the plan for the night, the
    last look; `updates/shell.json`), `kept.rs` (the running program copied into the data
    folder before the installer runs, and put back by the new program when it has to give
    the records back), `world.rs` (GitHub's release list, the download through the
    updater plugin, the API's permit, the backup, stopping the service). Every command
    that changes anything takes the person's session and asks the API first
    (`GET /updates/permit`); an update planned for the night is prepared in the name of
    the person who chose it, and only if that person still exists, is active and still
    holds `updates.manage`.
  - The order of an install: verify the package against the built-in key, make and check
    the backup, keep the program, write the journal, stop the service, hand the package to
    the plugin, restart. Anything that fails before the installer runs starts the service
    again and leaves Madrasa as it was, with the reason on the screen.
  - **`.deb`**: the new version and its notes are shown with the link to the release, an
    "Open the download" button and the one line to install it; nothing is installed by the
    app.
  - **Where no copy of the records can be made** (an external database whose account may
    not create a database), an update asked for through the app is refused before the
    backup, with the reason (`POST /updates/prepare`).
  - `GET /updates/policy` (anyone, signed in or not): whether this school looks daily.
    Nothing else is told. In `authz.rs` and `docs/permissions.md`.
  - 79 new strings, English and Urdu. The Urdu is the developer's and is listed in
    `docs/urdu-review.md` for a reader.
  - The fake shells of the browser tests (`e2e/support/desktop.ts`) and of the manual's
    screenshots (`docs/manual/tools/shoot.mjs`) answer the new commands.
- Tested:
  - The shell, 47 tests (`cargo test -p madrasa-desktop`), of which 15 on the flow with a
    fake clock, a fake release list and packages signed by a throwaway key: a package
    signed by another key, or changed after signing, is refused at the download and again
    from a file, and nothing is backed up or stopped; no backup, no install; an older or
    equal version is refused; Tonight runs at 23:00 and not before, a missed night is
    reported and not run at 9 in the morning, a plan whose chooser lost the permission is
    not run; Later is quiet until the next look; a person without the permission, or
    signed out, changes nothing; a `.deb` install is never replaced; **on Linux the
    updater plugin really replaces an AppImage-shaped program with the signed package,
    and the new program, finding the records given back, puts the kept one back
    byte for byte**. 6 on the kept program (a file, a folder, cut short while keeping,
    put back while it runs), 5 on the state, 2 on finding files and on which links may
    be opened (only this project's release pages).
  - Checked that the tests have teeth: with the backup's failure ignored and the
    signature check skipped, four of the flow tests fail.
  - The API, 11 tests (`crates/api/tests/updates.rs`): the three added here are the
    policy route, the night's plan prepared only while its chooser may, and the refusal
    where no copy can be made (no backup run, nothing in the journal or the audit log).
  - The UI, 16 tests (`updates.test.tsx`), and the whole frontend suite (308).
  - In a browser (`e2e/desktop/12-updates.spec.ts`, 8 tests): the notice, the notes and
    Later; Tonight and cancelling it; the daily look saved through the real API; a teacher
    is told a new version is there and can do nothing about it; the card and the dialog
    fit and keep their contrast at 1366×768 in English and Urdu, light and dark.
- **Not proven here** (tasks for `TESTING.md` in stage 6, on real machines):
  - The Windows installer replacing a running Madrasa and coming back up. On the Windows
    runner the parts are tested (keeping and putting back a program folder while a file
    of it is in use; verification); the installer itself is not run.
  - A real download from a real release: no release signed with the owner's key exists
    yet. The release list and the download are behind a seam that the tests fake.
  - The restart after an AppImage was replaced, and 23:00 on a real clock.
- Different from the plan, and why:
  - The look for a new version asks GitHub's public release list without signing in.
    GitHub allows 60 such questions an hour from one address; a school behind one address
    with many PCs asking at the same minute could be told to wait, which Madrasa shows as
    "could not look" and tries again the next day.
  - Not built: resuming a download that was cut. A cut download starts again.

### 2026-12-28 — Stage 4: the school server first, then its client PCs

- Done:
  - **This PC's proxy knows which version the school server runs** (`crates/api/src/outbox.rs`):
    it reads it from the heartbeat it already makes every two seconds, forgets it whenever
    the server stops answering (what comes back may be another version), and reports it
    with its own (`GET /__madrasa/outbox/status`: `program`, `server_version`, `order`).
  - **A PC ahead of its school server is refused by its own proxy**, in the backend: every
    request, signing in included, is answered `409 client_newer_than_server` with the two
    versions and which PC to update; nothing is sent to the server, nothing new is put in
    the line, and what already waits keeps waiting until the two agree. Nothing leaves this
    PC for a server that has not yet said which version it runs: the first request after
    a start, or after the link was lost, asks first.
  - **The screen for that** (`apps/desktop/src/app/OrderGate.tsx`) stands above everything
    that talks to the server: the two versions, that the school server is the PC to update
    and where, how many changes are kept waiting. It steps aside by itself when the two
    agree, and stays when the server merely goes out of reach.
  - **A PC behind its school server keeps working and is told** in the app's frame: those
    who may install get "Update this PC"; everyone else is told whom to ask. Settings →
    Updates on a client shows the school server's version. Where the school lets its PCs
    look by themselves, the shell looks for the server's version the same minute it learns
    it is behind (once for each version), instead of at tomorrow's look.
  - A client is offered **exactly its server's version** and nothing newer, from the release
    or from a file (the rule and its refusals came with stages 1 and 3; the shell now takes
    the server's version from its proxy, which answers also when it refuses everything
    else).
  - **Head office first** (`GET /updates/hub?to=<version>`, `updates.manage`): before the
    choice is made, the PC with the records asks its hub which version it runs. When the
    hub is behind the version about to be installed, the dialog says so with the hub's
    name and version and why (a hub does not take records from a school with a newer
    layout). It is said, not decided for the school. A school that has joined no hub, or
    whose hub does not answer in five seconds, is told nothing and is not held up.
  - Questions about updates are never left in the offline line (`/api/v1/updates/…` always
    needs the server).
  - 13 new strings, English and Urdu (the Urdu is in `docs/urdu-review.md`).
- Tested:
  - **Through the real API over TLS and the real proxy** (`crates/api/tests/offline.rs`):
    the server goes away, a student is entered and waits; the server comes back as an
    older version; for five seconds of heartbeats nothing is sent; reads, a change, a
    settings change and signing in are each refused with the message, the change is not
    queued, the server's student count and audit log do not move; the app is closed and
    opened again and its very first request is refused; the server is updated, and the
    student arrives exactly once. A second test: a PC behind its server is told and
    keeps working. With the guard on the queue taken out, the first test fails.
  - The rule by itself (labels do not decide; a server that states no readable version
    is not refused; not heard is not known) and that update questions are never queued.
  - The hub question against a real hub (`crates/api/tests/nexus_link.rs`): not joined,
    joined and behind, joined and level, nobody signed in, hub away (answered at once,
    with nothing claimed).
  - The shell (49 tests): a client whose server goes ahead is offered the server's
    version at its next minute and not the newest release, does not look again every
    minute, and does not go out by itself where the daily look is off.
  - The UI: the gate (3 tests), the card and the notice (6 more in `updates.test.tsx`).
  - In a browser, at 1366×768, English and Urdu, light and dark: the screen for a PC
    ahead of its server fits and keeps its contrast, shows no menu and no sign-in form
    behind it, and gives the app back when the proxy says the two agree; the notice for a
    PC behind leads to Settings, which names the server's version.
- **Not proven here:** two real PCs. The proxy and the API in these tests are the real
  ones, on one machine; a client PC and a server PC updated in the wrong order by hand is
  a task for `TESTING.md` (stage 6).
- Known limits:
  - The proxy compares versions at its heartbeat (every two seconds) and whenever the
    link was lost. A server replaced by another version in under two seconds without one
    failed request in between would be noticed at the next heartbeat, not before.
  - The hub question asks the hub at that moment. An unreachable hub means no warning.

### 2026-12-28 — Stage 5: the hub says when a newer image is published

- Done:
  - **The hub never updates itself.** A minute after it starts and once a day it reads the
    public list of Madrasa's releases (`crates/nexus/src/update.rs`) and remembers the
    newest one that is newer than itself. `NEXUS_UPDATE_CHECK=off` turns the looking off:
    such a hub asks nobody, also when "Check now" is asked of it past the console.
  - `GET /api/nexus/v1/system/update` (what the hub knows; asks nobody) and
    `POST /api/nexus/v1/system/update/look` ("Check now"), both `nexus.admin` only.
  - **The console**: a line above every page for administrators ("Madrasa Nexus 0.6.3-alpha
    is published. This hub runs 0.6.2-alpha. How to update"), and a **Hub version** page:
    the version running, when the hub last looked, Check now, the newer version with its
    date and release notes, and what to type on the server, each line with a Copy button:
    `docker pull ghcr.io/quietbytehq/madrasa-nexus:<version>`, the `NEXUS_IMAGE=` line for
    Compose's `.env`, `docker compose up -d`; back up first, hub before schools. Nothing on
    the page installs anything. English and Urdu (24 strings).
  - The request to GitHub says `Madrasa-Nexus/<version>` and nothing about the hub, its
    schools or the person asking.
  - The tag in the command comes from GitHub's list and ends up in a shell, so it is let
    through only if it could be the tag of an image (letters, digits, `.`, `-`, `_`); a
    release page is shown as a link only when it is on GitHub under this project.
  - `docs/nexus/deploy.md`: "When a newer version is published", the setting, what leaves
    the hub. Compose passes `NEXUS_UPDATE_CHECK` through; `.env.example` names it.
- Tested:
  - The rule, 9 tests: the newest published hub is named with its image and command;
    nothing when the hub runs the newest or something newer; a draft is not published; a
    hub of a plain version is not told about pre-releases; a tag with `;`, `$( )`,
    backticks, a space or a line break never reaches the command; a page elsewhere is not
    a link; long notes are cut at a character; a hub that does not look asks nobody.
  - The routes against a real hub on PostgreSQL, with the test's own list of releases on
    this machine, 5 tests: an administrator is told, with the image, the command, the
    notes and the page, and the hub's own question afterwards asks nobody again; the
    request carried no hub name, address, user, session or cookie; a hub on the newest
    version is told so; reports-only, escrow-only, a user with nothing and nobody signed
    in are refused on both routes and made the hub ask nobody; a hub told not to look asks
    nobody; a refused list (403), a list that is not a list and an unreachable list each
    say why in plain words, claim nothing, and keep what an earlier look found.
  - The setting (`NEXUS_UPDATE_CHECK`: on unless `off`, `false`, `0` or `no`).
  - The console, 6 tests: the page with a newer hub (commands, notes, link, Copy puts the
    command on the clipboard, no button that installs); Check now; the hub's own words
    when a look failed, without claiming to be up to date; a hub set not to look; Urdu,
    with the commands left to right; the line above every page for an administrator, and
    no question asked at all for a user who is not one.
  - In a browser against the real hub (10 tests in the console project pass): the hub
    started with `NEXUS_UPDATE_CHECK=off` says so, offers no check and answers the same
    past the console; the announced newer hub fits and keeps its contrast at 1366×768 in
    English and Urdu, light and dark, with no accessibility finding; the Hub version page
    is in the console's Urdu and dark sweep.
  - **Against the real GitHub, once, by hand from this machine** (a test kept out of the
    suite, `the_real_list_can_be_read`): the hub's own client read the real list over TLS
    and named `0.6.2-alpha` as the newest published, with
    `docker pull ghcr.io/quietbytehq/madrasa-nexus:0.6.2-alpha`.
  - The hub's whole suite (65 tests) and the frontend's (322) pass.
- **Not proven here:** a running container that is one release behind seeing the notice
  from the real list (there is no release newer than 0.6.2-alpha to see), and the pull
  itself. The registry is not asked whether the image exists: a published release is
  taken to have one, because the Release workflow pushes it in the same run.
- The browser tests' hub and the manual's screenshot hub are started with
  `NEXUS_UPDATE_CHECK=off`, so neither goes out to the internet.

### 2026-12-28 — Stage 6: the user guide, what to test by hand, and where in-app updates stand

- Done:
  - **User guide, English and Urdu, section 6a "Updating Madrasa"**: who can update;
    looking for a new version and what that sends; the three choices and what Madrasa does
    at each install, in order; a table of what Madrasa says when an update fails, what it
    means and what to do; the school server first, then the other PCs; a school without
    internet (Install from a file, with the `.sig`); AppImage and `.deb`; schools joined
    to a network. The guide's opening line ("nothing leaves the computer") now says what
    the look for a new version does.
  - **`TESTING.md` §14**, tasks 119 to 133: what only a person at a real PC can tell us,
    Windows first, and which tasks need a second release to exist.
  - **`docs/spec.md` §20**: what the software must do, the routes, and what is not proven.
  - **`docs/SECURITY.md`**: how updates are signed and verified (§4.6), a review of the
    update path (§4.8), and three risks: installers still carry no operating-system
    signature (13, reworded), one key signs every update (16), no real update on a real PC
    yet (17).
- Not done: a chapter in the PDF manual. Its layout refuses a step without a screenshot,
  and the screenshots are made by `scripts/manual-screenshots.sh` for the whole manual at
  once. The Urdu of the guide's new section has been read by nobody but its writer
  (`docs/urdu-review.md`).

#### Where in-app updates stand (ADR 0015, stages 0 to 6)

Built, and covered by automated tests that pass here and in CI:

- Signed packages and a manifest from the Release workflow; **unsigned, wrongly signed,
  altered, wrong-version and wrong-kind packages are refused** (stage 1).
- **A checked backup before**, the records copied and **put back exactly** when a migration
  fails or the start is cut short; the journal and the audit log (stage 2).
- Settings → Updates: check, notes, now / tonight / later, from a file, the kept program
  put back, the `.deb` link; **only principal and administrators** (stage 3).
- **A client never newer than its server**; offered exactly its server's version; prompted
  when behind; the hub-first warning (stage 4).
- The hub's notice with the `docker pull` command, no automatic update (stage 5).

**Not proven, and not to be claimed until someone has done it:**

- The Release workflow with the **owner's real key**: only the owner can run it
  (`docs/RELEASING.md`). Until the key's two secrets and the public key are in place, a
  release has no manifest and no install is offered anything.
- **The Windows installer started by Madrasa, from beginning to end**, including what
  Windows asks and whether Madrasa comes back by itself. CI builds the installer and runs
  the shell's tests on Windows; nobody has watched a real update there.
- A download of a **real release** from inside the running app; an **AppImage** replacing
  itself and starting again; the install **at 23:00 on a real clock**; **two real PCs**.
- No in-app update can happen before there are two releases that both carry the updater:
  the first one is installed by hand.

### 2026-12-28 — The owner's update key is built in

- Done:
  - The owner made the update key and added the two secrets
    (`TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) themselves. Its
    **public half** is now in `apps/desktop/src-tauri/tauri.conf.json`
    (`plugins.updater.pubkey`), exactly as the owner gave it: minisign key ID
    `353745865B3A2B4C`. Nothing of the private half or its password is in the repository,
    and nothing here ever saw them.
  - The unit test that reads the committed key
    (`the_committed_key_is_a_public_key_and_the_signed_version_is_required`) no longer
    accepts an empty value: a build without the key could never update itself.
  - `docs/RELEASING.md` and ADR 0015 say the key exists; `docs/TASKS-UPDATES.md` has it
    ticked.
- Tested here: the desktop crate's tests, with the release scripts' chain on a throwaway
  key (`MADRASA_TEST_RELEASE_SCRIPTS=1`); `scripts/check-update-key.sh` without the
  secrets, which says a public key is committed and that this run signs nothing.
- What this changes for a build: from this commit on, a packaged Madrasa looks for
  published releases and takes only what the owner's key signed. A developer's build
  (never packaged) still cannot update itself.
- Not in this entry: the Release workflow run by hand with the real key. It can only
  happen after this is merged, so its result is not written here. Until someone has seen
  its *Preflight* say that the key matches, the first item under "Not proven" above stands.

### 2026-12-30 — The key in the secret is not the pair of the committed one; the check now says which is which

- Seen: the Release workflow was run by hand on `main` twice with the owner's secrets
  (2026-12-28, run 52349503801; 2026-12-30, run 52788505208). Both times *Preflight*
  stopped at "The update key": **the private key in the secret is not the pair of the
  public key in `tauri.conf.json`**. The password opens the key (a signature was made);
  the signature does not verify under the committed public key. Nothing was built, signed
  or published either time, which is what the check is for.
- Not known from here: which half is the wrong one. Only the owner can see the key files.
- Done: `scripts/check-update-key.sh` now names each half by its **key ID** when they do
  not match, and the shared ID when they do. A key ID is public (it is in every signature
  and every public key); the secret's is read from the signature it has just made, never
  from the key. `docs/RELEASING.md` says how to find the ID of a key file.
- Tested: the release scripts' test (`MADRASA_TEST_RELEASE_SCRIPTS=1`) now also gives the
  script the private half of one throwaway key and the public half of another: it must
  stop, name both IDs, and print neither the private key nor the password. By hand: a
  throwaway private key against the committed public key gives the same failure as the
  Release runs, now with the two IDs.
- Still not proven: the Release workflow signing with the owner's real key.

### 2026-12-30 — The Release workflow signs with the owner's key
- The owner replaced both secrets with the key whose ID is `353745865B3A2B4C`, the one
  `tauri.conf.json` carries. The Release workflow, run by hand (no tag, run 52817275033),
  passed in every job. Preflight: "The signing key matches the public key built into the
  app. Key ID of both halves: 353745865B3A2B4C". The three desktop packages were signed
  as 0.6.2 and `latest.json` was made. No release and no tag were made.
- Not proven: an update installed on a school's PC from a published release (there is no
  published release this build could update to yet; TESTING.md says how to try it).

### 2027-01-01 — The third 24-hour run: nothing failed, but people waited; a backup is now checked without writing the school to the disk a second time (v0.7.0)

**The owner's third 24-hour long-run test** (v0.6.2): 0 failed requests, for the first
time. But 1,180 answers took over 2 s while every machine was up, 186 of them signing in
or out, the slowest 29.6 s (`GET /fees/vouchers`). Most often slow: `/auth/login`,
`/fees/vouchers`, `/attendance/sheet`, `/students`, `/dashboard`.

The version is 0.7.0 (`scripts/set-version.sh 0.7.0`); **no tag was made**. No migration.
The decision record is ADR 0016; the spec is §19.1 and §19.2.

**What was found** (measured here; the machine of the 24-hour run could not be examined):

- On this machine as it is (4 processors, a disk on which a sync costs next to nothing)
  nothing is slow: a release build of v0.6.2 on a school aged by 720,000 steps of the
  long-run test (271,000 audit lines, 80,000 sessions, 169 MB), 24 minutes, 20,950
  requests: only the exports themselves over 2 s. Held to two processors: the same.
- With PostgreSQL's disk writes limited to 40 MB/s and 120 writes a second (about an
  ordinary hard disk) the 24-hour run's pattern is there in 16 minutes: 26 answers over
  2 s, 9 of them signing in or out, the slowest 4.2 s, **all of them while a backup was
  being checked**, none while it was written or an export was built. Limited twice as
  hard: 17 of 509 sign-ins over 1 s, the slowest 8.2 s; saving attendance up to 7 s.
- Why: the check restored the backup into a database of its own. For a school of 169 MB
  each check put about 225 MB into PostgreSQL's write-ahead log, synced every index its
  migrations built, and ended with a checkpoint that is not spread out (dropping a
  database forces one). A sign-in and every save must have their own few bytes of that
  log on the disk before they are answered, and they queued behind the check
  (`LWLock:WALWrite` behind `IO:WALSync` in PostgreSQL's list of what each connection
  waits for). What the check writes grows with the audit log and the sessions, which only
  grow: that fits a run that gets slower over a day. ADR 0014 (v0.6.2) had moved the long
  jobs off the threads and connections of the requests, which is why nothing failed any
  more; it could not take them off the disk.
- Tried first and thrown away: keeping the check's database and making its tables
  unlogged. Worse (sign-ins up to 16 s).
- The listed routes that only read (`/fees/vouchers`, `/students`, `/dashboard`) were
  not slow here beyond 2 s. A reading for the 29.6 s, not a measurement: on a slower disk
  the saves that wait hold the eight database connections the requests share, and the
  lists wait for a connection.

**Done:**

- *The check* (`madrasa_db::backup::test_restore`, ADR 0016): the backup is loaded into
  temporary copies of the school's tables (`CREATE TEMPORARY TABLE … (LIKE …
  INCLUDING ALL)`, the foreign keys made again between the copies) on a connection of its
  own, counted table by table, and thrown away. PostgreSQL does not log temporary tables,
  does not sync them and leaves them out of checkpoints. Tables that nothing refers to
  (audit log, sessions, attendance entries, marks) are counted and emptied every 4 MB.
  Every statement that writes names `pg_temp.<table>`; the school's own tables cannot be
  touched. The copies are made in one short transaction that is committed before the
  loading, so a restore never waits behind a check. The account needs the right to make
  temporary tables, no longer the right to create databases. A database left behind by a
  check of 0.6.2 or earlier is removed by the next check.
- *What the check no longer proves* (ADR 0016): the primary key of a table nothing refers
  to is checked within each 4 MB, not across the table; the migrations are not run from
  empty on every check (CI and the upgrade test do that).
- *Wording*: "restored into a temporary database" is now "restored into a temporary
  copy" on the Backup page (English and Urdu: عارضی نقل), in the user guides, the manual's
  text, TESTING.md and the Urdu glossary. "The check needs free disk space about the size
  of the database" is gone from the guides and the manual. The manual's PDFs and
  screenshots were not made again (the Backup page's line changes by two words).
- *The long-run test judges waiting* (`scripts/load/soak.mjs`): it **fails** when, while
  every machine involved is up, a sign-in or sign-out takes over 2 s, a screen over 2 s,
  or a typeset document (a voucher PDF) over 10 s. "Back up now" and "Export everything"
  themselves are not judged. It reports the sign-ins (half within, 99 in 100 within, the
  slowest, how many over 1 s), lists the slowest answers that broke a limit with the long
  job going on at that moment (`backup`, `export`, `check`), and writes every answer over
  half a second to `slow.csv`. An answer measured across a moment when the test itself
  stood still (its own timer more than half a second late) is left out and counted
  apart. New settings: `SOAK_SIGNIN_LIMIT_MS`, `SOAK_SCREEN_LIMIT_MS`,
  `SOAK_DOCUMENT_LIMIT_MS`, `SOAK_EXISTING=1` (run again on the school an earlier run
  left in `SOAK_DATABASE_URL`), `SOAK_RUST_LOG`. CI keeps `slow.csv` with the other
  results of both its runs (6 minutes with restarts, 30 minutes without).
- *Development builds* hash passwords with the optimizer on (`[profile.dev.package.argon2]`
  and `blake2`): CI judges sign-in times on a development build, where an unoptimized
  hash alone took about half a second.

**Measured with the new check** (release build, the aged school, outside PostgreSQL 16):

| Disk, processors, minutes | Build | Sign-ins: 99 in 100 within / slowest / over 1 s | Over 2 s, not counting the backups and exports themselves |
| --- | --- | --- | --- |
| 40 MB/s and 120 writes/s, 4, 16 | v0.6.2 | not measured by that run | 15 (9 signing in or out, 6 saving attendance), slowest 4.2 s |
| 40 MB/s and 120 writes/s, 4, 16 | new | 0.13 s / 0.46 s / 0 of 785 | 0 |
| fast, 2, 12 | v0.6.2 | 0.18 s / 0.48 s / 0 of 508 | 0 |
| fast, 2, 12 | new | 0.07 s / 0.11 s / 0 of 550 | 0 |
| 40 MB/s and 120 writes/s, 2, 12 | new | 0.14 s / 0.21 s / 0 of 546 | 0 |
| 20 MB/s and 60 writes/s, 2, 12 | v0.6.2 | 3.1 s / 8.2 s / 17 of 509 | 33 (12 signing in or out, 21 saving attendance), slowest 8.2 s |
| 20 MB/s and 60 writes/s, 2, 12 | new | 0.29 s / 0.41 s / 0 of 596 | 0 |

In every run with the new check each backup's check was `verified`, 10 to 22 s after its
file was written. The big school of the load test (5,040 students, 4.2 million records,
1.2 GB; fast disk, nobody else at work): old check 91 s and 2,162 MB of write-ahead log;
new check 127 s, 17 MB of log, 178 MB in temporary files at its peak.

**Tested** (all of it run here, on the final code unless said otherwise):

- `crates/db/tests/backup.rs`, new `a_test_restore_counts_every_row_and_changes_nothing`:
  a dump with 40,000 audit lines (12 MB, with line breaks, tabs and backslashes inside
  values) is counted right; the connection holds no lock on the school's tables while it
  loads; nothing temporary is left; every table's count, a hash of the audit log and the
  number of tables and indexes are the same before and after; a second check on the same
  connection works; a file of rubbish, half a file and a file cut 12 bytes short are
  refused; a row whose parent is missing is refused (23503) and so is a key twice (23505).
- `crates/api/tests/check_writes_little.rs`, new: the check of a backup of 120,000 audit
  lines (40 MB) may add 24 MB to the write-ahead log; it adds 4.6 to 6.2 MB. Run against
  the old check: 87.9 MB, fails.
- `crates/api/tests/backup.rs`: a check removes a `…_check_…` database an old version
  left, leaves no connection and no table of its own, and says "Restored into a temporary
  copy and counted: all N records are there."; a backup that cannot be restored whole
  still fails its check. `crates/api/tests/background.rs`: a check does nothing while
  another long job has the turn, and leaves no connection.
  `crates/api/tests/signin_during_check.rs` (v0.6.2's): 744 sign-ins during a check of
  19.5 s, the slowest 0.17 s (a quiet sign-in on a development build now takes 0.03 s;
  it took 0.47 s before the password hash was built optimized).
- The whole workspace: `cargo test --workspace --exclude madrasa-desktop` and
  `-p madrasa-desktop --no-default-features` pass; `cargo fmt --check`; clippy (1.101.0,
  `-D warnings`) on both. Front end: lint, type check, format check, the Backup page's and
  the translations' tests, then all 322 tests. Lock files in step (`scripts/check-lockfile.sh`).
- The long-run test as CI runs it (development build, everything on two processors):
  6 minutes with three restarts, one a power cut: passed, 299 sign-ins, the slowest
  0.13 s; 30 minutes without a restart: passed, 24,870 requests, 1,354 sign-ins, the
  slowest 0.15 s, nothing over 2 s but the 11 exports, 4 backups and one voucher PDF
  (3.1 s, the first of the run), memory +0.2 MB an hour, 11 checks `verified`.
- The long-run test's judgement itself: on v0.6.2 with the harder disk limit it ends
  `failed` with "12 sign-ins or sign-outs took over 2.0 s" and "21 screens took over
  2.0 s" and lists them; on the new build, same conditions, `passed`.
- Browser tests, desktop (`scripts/e2e.sh --project=desktop`, run while the 30-minute
  long-run test was using the same machine): 53 passed, 1 failed, and not in anything
  this change touches: in `12-updates.spec.ts` ("tonight says the hour…") the "what is
  new" dialog was open again after "Tonight at 11 pm" had been chosen and covered the
  next button. Run again by itself 15 times, and 15 times squeezed onto one busy
  processor: passed every time. **Not explained.** A reading, not confirmed: the card
  opens the dialog whenever the offer changes while the address still says `?update=1`,
  and the address is cleared a moment later than the choice can be made on a starved
  machine. Left as it is; if it shows in CI it is to be fixed there, not retried.
- Not run: the console and parent browser tests (nothing of theirs changed), the load
  test (`scripts/load-test.sh`; its big school was used by hand for the figures above),
  the upgrade test (CI runs it), the bundled PostgreSQL (it does not run as root here;
  CI's two long-run jobs use it).

**CI, first round:** the dependency audit failed, on `pnpm audit --audit-level high`:
five advisories published since the last merge, four in `ws` (below 8.23.4, through
jsdom, which the front end's tests use) and one in `js-yaml` (below 4.3.3, through
eslint). Neither is part of what Madrasa ships. The lock file now names `ws` 8.23.4 and
`js-yaml` 4.3.3, nothing else changed in it; the audit passes here (five moderate ones
are left, which it does not fail on), a frozen install works, lint and the 322 tests pass.

**CI, second round:** the Windows tests of the desktop shell failed in one test of the
in-app updates (`only_someone_who_may_install_updates_can_do_any_of_it`): the program
file it had made held "the new program", which that test never writes. Cause: the tests'
shared helper named each test's folder by process and clock, and two tests that asked
within one tick of the clock (100 ns on Windows) got the same folder; another test's
install landed in it. Shown here by giving the helper a 100 ns clock: of 3,200 folders
asked for by 8 threads, 4 to 12 were given twice, three runs out of three. The helper
now names folders with a UUID; a new test (`every_test_gets_a_folder_of_its_own`) asks
for 3,200 at once and fails on any shared one. Nothing of the shipped program changed.

**Not proven, and what decides it:**

- **That the waiting is gone on the owner's machine.** The cause was found on a disk made
  slow on purpose; the slowest answer reproduced was 8.2 s, not 29.6 s, and the lists
  that only read were never slow here. The next 24-hour run on v0.7.0 decides. It now
  fails by itself if a sign-in or a screen takes over 2 s, and its `slow.csv` says during
  which long job each slow answer came; if it fails, that file and `results.md` are what
  to send.
- "Sign-in under 1 s": held in every run above with the new check (slowest 0.46 s). The
  long-run test reports sign-ins over 1 s and fails at 2 s, as asked; on CI's shared
  machines a limit of 1 s would fail for reasons that are not the server's.
- A big school on a slow disk during a check: not measured (ADR 0016, Consequences).
- The backup itself and "Export everything" still read every table while people work.
  Neither made anyone wait in any run here.

## Brand identity

The brand sheet (`assets/brand/Madrasa_Brand_Identity_Showcase.png`) applied across the
product, without layout or feature changes (ADR 0008, spec §8.1).

- **Source files.** `assets/brand/tools/build_svg.py` draws the emblem and outlines the
  wordmark: `madrasa-icon.svg` (the app icon, source of every icon size), `madrasa-mark.svg`
  (the emblem), `madrasa-logo(-dark).svg` and `madrasa-logo-vertical(-dark).svg`.
- **Icons.** `assets/brand/generate-icons.sh` writes the desktop icon sets of both apps
  (Windows `.ico`, Linux PNGs, `.icns`, Store logos) and the parent app's Android launcher
  icons (legacy, round, adaptive; every density) from `madrasa-icon.svg`.
  `scripts/build-parent-apk.sh` copies the Android ones into the generated project.
- **Tokens.** Navy `#0B2557`, blue `#0757BA`, a new `gold` (`#F5B13B`), re-tinted selection,
  text and border; a dark palette in the brand's night blue. `font-display` (Merriweather
  Black, bundled) for the product name. One set for the desktop app, the parent app and the
  Nexus console.
- **Logo in the product.** The emblem replaces the "M" square at the same size in the sidebar
  header, desktop login and first-run screens, the console's header, login and setup, and the
  parent app. The startup screen shows the vertical logo (static HTML first, then the app's
  own while it starts). Vouchers, report cards and offer letters (server PDFs) and the voucher,
  receipt and report card print views carry the emblem. README has the logo as its header.

**Tested:** `cargo fmt`, clippy (`-D warnings`) on the API, the PDF unit tests (the emblem is
embedded; no other file can be read by the typesetter) and the API tests that produce PDFs
(fees, exams, admissions, alpha2, reports, international, polish); desktop 229 and parent 37
vitest tests (two new for the brand components), lint, format and type checks, the desktop,
console and parent builds. Every main screen of the three apps photographed before and after
with Playwright in light and dark against the demo school and demo network (in the PR).

**Not tested here:** the Windows installer and the APK on a phone with the new icons (CI builds
both); how launchers other than a circle mask crop the adaptive icon.

## Working offline

Goal: no school loses work because the network or the school server dropped (ADR 0009,
spec §18, user guide §19 in English and Urdu, TESTING.md tasks 66 to 72).

- **LAN client outbox** (`crates/api/src/outbox.rs`, in the client's loopback proxy): screens
  keep showing their last copy while the server is away; changes are queued (AES-256-GCM on
  disk) and sent in order on reconnect; "X waiting" in the top bar; changes that need the
  server there and then (sign-in, backup, imports, settings) are refused plainly.
- **Never twice**: an `Idempotency-Key` on every change from the first attempt, honoured by a
  new server middleware (`idempotency_keys`, migration 0030); repeats get the first answer.
- **Provisional receipts**: `P-<PC>-<n>` printed at once, kept on the real receipt
  (`fee_receipts.provisional_no`), real number shown afterwards; overpayments flagged.
- **Conflicts** by the sync rules: field-level merge (server's value wins a clash, yours
  listed), attendance later-mark-stands on the server (a teacher's queued sheet never
  overrides saved marks), receipts both stand. All shown in the badge's panel.
- **Connection badge** on every screen (desktop and parent app): Connected / Reconnecting /
  Offline, waiting count, things to read, head office sync when joined.
- **Encrypted drafts** for every form (Web Crypto AES-GCM, non-extractable key in
  IndexedDB), offered back after a crash or restart; never passwords.

**Tested:** `crates/api/tests/offline.rs` against the real API over TLS and the real proxy:
unplug the server mid-entry, queue a new student (Save pressed twice), an edit, two payments
(one pressed twice) and an attendance sheet while another PC changes the same records;
restart the client still offline (queue and cache intact and unreadable on disk); reconnect
and check exact counts (3 students, 3 receipts with 2 provisional, 1 sheet), no duplicates,
the field merge, attendance merge, overpaid notice, the replay of a key, a reused key
refused. Also: a teacher's queued sheet never overrides saved marks; a change queued under an
expired session waits for the same person, not another. Unit tests for the merge, sealing
and restart of the outbox, the idempotency hash, queued-time parsing, overwritten headers,
the outbox folder name. UI: 9 new desktop tests (badge states, panel lists, Urdu labels,
queued error and toast, provisional receipt print before and after, drafts encrypted,
restored after a restart, never passwords, cleared on save) and 2 parent app tests. Full Rust
workspace, lint, format, type checks and builds.

**Not tested here:** a real cable pulled on a real school network (tests stop and start the
server process on one machine); WebView2 and WebKitGTK storage of the drafts key (tests use
an in-memory key; where IndexedDB or Web Crypto is missing, drafts are not kept at all).

## Summary for the owner — Parent app alpha

The parent app alpha was built as one design pull request and seven stage pull requests,
each started from the latest `main` and merged only after CI was green on Linux and
Windows: #53 the design and task list, #54 notices and messages as school records, #55
parent accounts and access codes at the hub, #56 what a parent can see at the hub, #57
the school's screens, #58 the app, #59 the Android package, and this close-out.

**Lite and Standard keep working unchanged.** A school that has not joined a hub gets
three empty tables and four permissions from a migration, and nothing else: no sidebar
entry, no background task, no network call. Every existing Lite, Standard and Nexus test
still passes, and the school's report card answers are byte-for-byte what they were (the
calculation moved to a shared crate so the hub can run the same code).

### What was built

| Asked for | Built | Where |
| --- | --- | --- |
| A parent app for Android in `apps/parent`, Tauri 2 mobile | `apps/parent`: React front end and a Tauri 2 mobile shell; the Android project is generated at build time | stage 5, spec §17.5 |
| The same design system as the desktop app | It imports the desktop app's components, tokens and fonts directly (`@/…`); nothing was copied | stage 5 |
| English and Urdu | 135 `parent.*` strings in each; right-to-left layout; class names, codes and amounts kept left to right | stage 5 |
| Parents log in | Accounts at the hub: phone number and password, opened with a one-time access code the school prints on a slip. One account can hold children at several schools | stage 2, spec §17.2 |
| Pick a child | "My children" lists every child across the schools that gave access | stages 3 and 5 |
| Attendance | Month by month with counts and percentage, and the year so far | stages 3 and 5 |
| Results and report cards | The school's own report card calculation, from **approved** marks sheets only, on screen | stage 3, spec §17.3 |
| Fee status and vouchers | Amount due, each voucher with its lines, payments received. Read-only | stages 3 and 5 |
| School notices | Written at the school for the whole school or chosen classes; draft, publish, withdraw | stages 1, 4, 5 |
| One-to-one messaging with the class teacher | A conversation per child and guardian; only that section's class teacher answers | stages 1, 3, 4, 5 |
| Principal can view threads | `messages.view_all`: reads every conversation, answers none | stages 1 and 4 |
| Connects to the Nexus hub; hub endpoints in `crates/nexus` | `/parent/…` routes: accounts, children, and six sections per child | stages 2 and 3 |
| A parent only ever sees their own children | One check in front of every route, in the school's own schema; anything else is the same `404` | stage 3 |
| Android APK built in CI | Job *Parent app (Android APK)* on every pull request; artifact `madrasa-parent-apk` | stage 6, spec §17.6 |
| APK attached to releases | The Release workflow builds, signs and attaches it to the draft release | stage 6 |
| (not asked, needed to use it) | The school's "Parent app" screens (access codes with a printable slip, notices, messages); demo data and demo access codes; tester and user guides | stages 4 and 7 |

Automated tests added: 7 unit tests of the rules in `madrasa_core`; 3 database tests of
the sync of messages, notices and permission grants; 4 database tests of the hub (accounts
and codes; the seven kinds of "not yours" on all nine child routes; messages both ways); 1
test of the school's own routes and 2 end-to-end tests of a real school API against a live
hub (one compares every figure a parent sees with the school's own answers); additions to
the demo data and demo network tests; 15 tests of the school's screens and 37 tests of the
app. CI builds the Android package and signs it on every pull request.

### What to test by hand

Follow TESTING.md section 8 (tasks 49 to 59). What the automated tests cannot prove:

1. **The app on a real Android phone. This has never been done.** The package is built
   and signed by CI, and the same front end was walked through in a phone-sized browser,
   but nobody has installed the APK. Please install it and report from the first screen
   on: does it install and open, does the keyboard cover the fields, does the back button
   behave, does Urdu look right in the phone's own text rendering.
2. **A phone needs the hub on `https://`.** Android and the app both refuse plain
   `http://` except to the phone itself, so a hub on a PC's LAN address cannot be used
   from a phone. The hub's HTTPS profile (Caddy with a real domain) has still not been
   run by us (see the Nexus summary below). Until it has, the browser on the hub PC is the
   only way we have tried the app.
3. **The Urdu wording**, by someone who reads Urdu natively: the app's strings and the
   school's Parent app screens were written by the developer and checked only for layout.
4. **Printing the access slip** on a real printer (it was checked in print layout only).
5. **Real records.** Everything was tried with made-up schools. With a real class: do the
   figures in the app match the printed report card and the fee voucher exactly?

### Decisions left to you

1. **The signing key, before any parent gets the app.** No key exists yet, so every build
   is signed with a throwaway test key (the file name says `-testkey`). Such a build cannot
   be updated: the next one needs the old app removed first. `docs/RELEASING.md` ("The
   parent app (Android)") gives the one command to make a key and the four secrets to add.
   Keep the key safe: losing it means parents can never update.
2. **When to release.** Nothing was tagged and the version was not changed (0.4.1). The
   next tag will build and attach the APK. The attach step has never run, because it only
   runs on a tag; watch it the first time.
3. **Position in class.** A parent sees the child's position in class for an assessment
   once every marks sheet of it is approved, because the school's report card has it. Some
   schools do not tell parents positions. There is no setting for this yet: say if it
   should be hidden, or made a school setting.
4. **Forgotten passwords** are handled by the school giving a new access code; there is no
   SMS or email. Acceptable for the alpha, or is self-service needed?
5. **Messages are not instant** and there are no notifications: a message travels with the
   school's sync (within seconds while the school is online, otherwise at its next
   connection), and the parent sees an answer when they open the app. Push notifications
   would need Google's messaging service and are not built.
6. **Who may give access**: administrators and the principal (`parents.manage`). Class
   teachers cannot. Change the role grants if teachers should hand out slips.
7. **One guardian record, one code.** A code opens the children linked to that guardian
   record. Where the school entered the same parent as separate guardian records for each
   child, each record needs its own code (the parent can add them all to one account).
   Merging duplicate guardians is not part of this work.
8. **What the app leaves out on purpose**: teachers' notes on attendance, who received a
   payment and payment references, anything of another family. Fees show discounts and
   concessions as on the voucher. Say if any of this should change.
9. **Limits**: a message is at most 2,000 characters; a parent may send 20 an hour about
   one child; an access code lasts 14 days; five wrong passwords lock an account for 15
   minutes. All are constants, easy to change.
10. **The old "Parents" entry.** The Nexus edition's sidebar still has a "Parents — Coming
    soon" placeholder from the first milestone (feature `parents_portal`). The Parent app
    area replaces its purpose. It was left untouched because it is outside this work:
    remove it, or tell me what it was meant to become.
11. **Not built**: an iPhone version, a Google Play listing, payments in the app, report
    cards as PDF in the app, attachments in messages, changing the password inside the app.
12. `CLAUDE.md` still lists only `apps/desktop` under the folder layout; I did not edit
    your instructions file. `README.md` has the new folders.

## Summary for the owner — Nexus alpha

The Nexus alpha was built as one design pull request and nine stage pull requests, each
from a clean `main` and merged only after CI was green on Linux and Windows (#42 the design,
#43 hub and container, #44 sync engine, #45 receipts and attendance, #46 joining and
leaving, #47 reports, #48 key escrow, #49 console and corrections, #50 deployment
templates, then this close-out). A school that has not joined a hub is unchanged: no extra
triggers, no background task, no network call, and every Lite and Standard test still
passes.

### What was built

| Asked for | Built | Where |
| --- | --- | --- |
| Hub server in `crates/nexus` | `madrasa-nexus`: its own API (`/api/nexus/v1`), users, permissions, audit log | stage 1, spec §16.1–16.2 |
| Docker image and Compose file | `deploy/nexus/Dockerfile` (hub and console, non-root, health check), `docker-compose.yml` (hub, PostgreSQL 16, optional HTTPS) | stages 1 and 7 |
| Azure and Google Cloud templates | `deploy/nexus/azure` (Bicep), `deploy/nexus/gcp` (Terraform), guide | stage 8 |
| Schools joining and leaving, data kept separate | One PostgreSQL schema per school; one-time join codes; leave, remove, archive, purge | stage 4, spec §16.5 |
| Sync engine: field-level timestamps | Every field carries its own stamp; only changed fields are sent | stage 2, spec §16.3 |
| Head office wins on the same field | Yes, and the losing value is logged on both sides | stages 2 and 7 |
| Receipts and attendance always merged | Receipts from both sides are all kept; attendance marks for the same day are folded, later mark standing | stage 3, spec §16.4 |
| Overwritten values logged | The overwrite log, shown in the school (Settings → School network) and in the console | stages 2, 4, 7 |
| Network-wide reports | Five reports, JSON, Excel and CSV, English and Urdu, totals per currency | stage 5, spec §16.6 |
| Backup key escrow | Sealed deposit, release with passphrase and reason, the school always told | stage 6, spec §16.7 |
| (not asked, needed to use it) | Web console for head office; corrections to names and contact details; demo network | stages 7 and 9, spec §16.8 |

Automated tests added for Nexus: 20 unit tests of the sync rules and 6 of the escrow
cryptography in `madrasa_core`; 20 database tests of the sync engine (including a demo
school of 20,687 records uploaded and compared); 17 unit and 19 database tests of the hub;
4 end-to-end tests of a school's API against a real hub over HTTP; 23 screen tests (the
school's Nexus card and the console). CI also builds the image, starts the Compose stack
and runs a smoke test that loads the console, sets the hub up and signs in.

### What to test by hand

Follow TESTING.md section 7 (tasks 39 to 48). The points that automated tests cannot prove:

1. **A real cloud deployment.** Neither the Azure template nor the Google Cloud module has
   ever been deployed: no cloud account was available, and the tools could not be run on the
   build machine, so the only check is CI building and validating them. Expect to fix
   something on the first try. Before it can work at all: tag a release (the first hub image
   is published then) and make the image package public on GitHub.
2. **Schools on other PCs over real HTTPS.** Every automated test uses a local address. The
   Compose `https` profile (Caddy) has not been run with a real domain.
3. **The console in a browser, by a person.** It was driven once through a real browser
   against a local hub and a demo school of 1,200 students (setup, invitation, join, reports,
   a correction arriving at the school, Urdu). Releasing a key from the console screen was
   not tried by hand (the release itself is tested).
4. **Task 43, the conflict rule**, with real people at two desks: it is the heart of the
   design and worth seeing once.
5. **Task 45, a lost backup password**, end to end with a real backup file.
6. **Two real schools** (task 48): compare each report figure with the school's own reports.

### What is not built, or not proven

- **Head office cannot enter records.** The console corrects names and contact details
  only. It has no screens for receipts, attendance or marks, so "both sides entered a
  receipt" can only happen through the API today; the merge rules for it are tested there.
- **One hub instance.** The alpha hub must run as a single instance (the templates enforce
  it). It has not been load-tested with many schools.
- **No in-place replacement of a school's sync key or of a backup data key.** A leaked sync
  key means removing the school and inviting it again; a released backup key keeps opening
  that school's backups and must be guarded like the recovery key.
- **Number sequences are not synced.** If head office ever issues receipts or admits
  students it will need its own number series; today it issues none.
- **Sync is every five minutes or on demand**, not instant, and a school that restores an
  old backup needs *Send everything again* from the console to catch up.
- **No version bump or release** was made: the hub reports 0.3.1.

### Decisions left for the owner

- **Should leaving a backup key be required to join?** It is optional now, the school's
  choice.
- **Should releasing a key need two people?** Now one user with the release permission, the
  passphrase and a reason is enough; every release is logged and shown to the school.
- **Who holds the escrow passphrase, and where is it written down?** If it is lost, no key
  can ever be released.
- **When a school leaves, its sealed backup key is erased at once.** This is stricter than
  the design document (which kept it until the archive was deleted), so that a key can never
  be released without the school being told. Say if you want the other behaviour.
- **How long to keep the archive of a school that left.** Nothing deletes it automatically;
  an administrator deletes it by typing the school's code.
- **Which details head office may correct.** Now: the school's name and city; students'
  name, father's name and address; guardians' name, phone, email and address; staff name,
  father's name, phone and email. The list is one table in the code.
- **Who gets which hub permission** (administer, read reports, release keys). The first
  administrator has all three.
- **Where to run the hub** (one machine with Compose, Azure or Google Cloud), and who makes
  the first cloud deployment.
- **When to tag the first release that carries the hub**, which is also what publishes the
  image.

## Summary for the owner — Standard alpha

The Standard alpha was built in eleven pull requests, each from a clean `main` with CI green
on Linux and Windows (#29 the task list, #30 foundation, #31 timetable, #32 leave, #33
admissions, #34 library, #35 transport, #36 hostel, #37 inventory, #38 directory login, #39
read-only API, then this close-out). Every module sits behind the edition setting: a Lite
install keeps the same screens and endpoints, every Lite test stays green, and switching an
install to Standard in Settings → Edition adds the modules without touching existing data.

### What to test by hand

Follow TESTING.md section 5 (tasks 27–38) on the demo school after switching it to
Standard. The points that cannot be proven in CI:

1. **Timetable on paper (task 27).** Print a section grid and a teacher grid; check the
   period times and breaks match the shift, and that a double period prints as one block.
   Generate again after changing a lesson and read the check findings.
2. **Leave and attendance in step (tasks 28–29).** Approve a staff request, then open the
   staff attendance register for those days; try to mark the person present. Record a
   student leave and mark the section's attendance.
3. **Admissions without retyping (task 30).** Convert an admitted application and compare
   the student's profile, guardian and admission voucher with the application. Print the
   offer letter in Urdu and check the layout.
4. **Library desk with a barcode scanner (task 31)**, if the school has one: scan an
   accession number into the desk's field and confirm it looks the copy up at once.
5. **Transport and hostel fees (tasks 32–33).** Generate a month's vouchers for a section
   with riders and residents and read the voucher lines and totals; print one.
6. **Store (task 34)**: record a day's issues as the store keeper would, then run the
   movements report for the month.
7. **Directory login (task 36)** against the school's real Active Directory: this is the one
   feature whose wire protocol has no automated test. Test the bind account first, then a
   user lookup, then a real login, a wrong password and a disabled account.
8. **Read-only API (task 37)** from the system that will consume it (a portal, a BI tool):
   issue a key limited to its address, call `/students` and `/attendance/daily`, confirm
   the ETag round trip and that the call log fills.
9. **Roles**: log in as the librarian and the store keeper and check what they can and
   cannot open; the matrix in `docs/permissions.md` is the reference.

The demo school's read-only key is `mk_demo-readonly-key-0000000000000000000` (demo
installs only; the loader refuses to run next to a real school).

### Decisions left for the owner

- **Who approves leave.** The default is the principal and the administrator
  (`leave.approve`); Leave → Settings can name one approver instead.
- **Fines and charges on vouchers.** Library fines, transport and hostel charges only reach
  vouchers when a fee head is chosen in each module's settings; until then fines are settled
  at the desk and charges are informational. Decide the heads before the first monthly run.
- **Admission fee.** Conversion raises the admission voucher only when the application has
  an offer fee and the admissions fee head is set.
- **Hostel consent.** Each hostel decides whether leave-outs need recorded guardian consent.
- **Directory group mapping.** Which groups grant which roles, and whether people in no mapped
  group get a default role or are refused. Local accounts (the setup administrator and
  anything created in Users) always keep their password.
- **Read-only API scopes and addresses.** Issue one key per consuming system with only the
  scopes it needs; limit it to that system's address when it has a fixed one.
- **Instance key.** The directory bind password is sealed with a key kept in the database
  (ADR 0004); moving it to a key file on the server is a later hardening step.
- **Transport capacity** is a warning, not a block: a route can carry more students than
  seats, on purpose, for schools that run two trips.

## Summary for the owner — M2 (Lite complete)

M2 was built in nine pull requests, each from a clean `main` with CI green on Linux and
Windows (#18 stage 1, #19 stage 2, #20 stage 3, #21 stage 4, #22 stage 5, then stages 6, 7,
8 and the close-out). Nothing that worked in M1 behaves differently unless a stage says so:
every existing exam setup became one term holding its assessments, every student still takes
every class subject until the office allocates subjects, and no permission changed meaning.

### What to test by hand

Follow TESTING.md tasks 18–25 on the demo school, in this order:

1. **Reports (tasks 18–19).** Run a student list, a fee collection and an attendance report
   in English and in Urdu; download each as PDF and Excel. Log in as a teacher and check the
   Reports page only offers attendance and exam reports for that teacher's sections.
2. **Custom report (task 20).** Build a report from the catalogue, preview it, save it, share
   it, and run it as the accountant.
3. **Boards (task 21).** Register a class for a board exam, import a results file with a
   deliberate error, fix it, import, undo, and check the student's profile and the board
   reports agree.
4. **Terms (task 22).** Add a second term to the demo year, move an assessment into it, add a
   calculated "best of" component, and look at a report card with two terms.
5. **Subjects per student (task 23).** Change a grade 9 student's group, open Marks entry for
   Biology, and confirm only the students who take Biology are listed.
6. **Allocation screens (task 24).** Change a teacher in the grid, move two students between
   sections, and apply a balancing proposal.
7. **Consents (task 25).** Record consents for a section, withdraw one on the profile, and
   run the three consent reports.

### Decisions left for the owner

- **Teacher access to reports.** Teachers run attendance and exam reports for their own
  sections only, and never fee or student-list reports. If class teachers should print
  their section's student list, grant `reports.read` to the teacher role in Settings → Users.
- **Shared custom reports.** Only the principal and admin can share a saved report with
  everyone; the accountant can save private ones. Change the `reports.manage` grant if the
  accountant should share too.
- **Board grading.** Each board carries its own pass mark and grade bands; the demo uses BISE
  Karachi's. Set the real boards' bands before importing results.
- **Default exam structure.** A new academic year proposes two terms (two assessments each)
  on the Setup page; the API default stays one term so scripts and older clients are
  unaffected. Pick the structure the school actually follows before the first marks go in.
- **Electives and groups.** Marking subjects as electives changes nothing until a student is
  allocated. Decide whether the office allocates per section (Subject allocation page) or
  imports from the admission forms (Excel import).
- **Balancing sections.** The proposal moves the last-admitted students and ignores capacity;
  it is only a preview, so nothing moves until applied. Tick students who must stay first.
- **Consents.** Which consents are required for everyone versus a class range, and which
  renew every year, is a school policy: set the types before the office starts recording.
- **Roll numbers after moves.** Default is a fresh number in the new section; "keep" is there
  for schools that number across the class.

## Summary for the owner — Stages 5, 6 and 7 (night run of 2026-10-30/31)

All three stages are merged into `main` in order (pull requests #6, #7 and #8),
each from a clean `main` with CI green on Linux and Windows. What changed, in short:

- **Stage 5 — Backup and restore.** Nightly encrypted backups (`.mbk`, AES-256-GCM, per-file
  key wrapped for the school's key pair so no password is needed at night), restore with the
  backup password or the recovery key, preview before restore, tamper detection, password
  change that applies to new backups only, dashboard warning after two days, everything
  audited.
- **Stage 6 — Import and export.** Excel/CSV import wizard for students + guardians, staff and
  opening fee balances with templates, automatic column matching (English and Urdu
  headings), cleanup of messy data, row-level checks, duplicate handling, batches with
  one-click rollback; Excel/CSV export on every list.
- **Stage 7 — Pilot readiness.** Year rollover, permission matrix document, dashboard with
  real figures, performance check with the pilot profile, user guide in both languages,
  manual installer builds.

**Please test by hand** (things that cannot be proven in CI):

1. Install the Windows build from the Release workflow artifacts on a school PC; run the
   setup wizard; confirm the bundled database starts and the nightly backup lands in
   `Documents\Madrasa Backups`. Point the backup folder at a USB drive and a network share.
2. Restore a backup on a second PC with the recovery key (the pilot's disaster scenario).
3. Import the pilot school's real student register through the wizard (on a copy, not on the
   production install) and look at the preview errors; the column matching is built for
   varied headings but real files will show gaps.
4. Walk one month of the real routine: generate vouchers, collect fees, mark attendance,
   enter and approve marks, print a report card and a voucher, in Urdu as well as English.
5. On the last day of the year, run the rollover preview and check the destinations.
6. Leave the app running past midnight with an overdue voucher and confirm the late fee
   appears on its own (and that a waived one stays waived).
7. LAN mode on two or more real PCs over the school Wi-Fi: server on one, clients on the
   others, the Windows firewall prompt, the fingerprint check, and several teachers entering
   marks at once (TESTING.md §6 and task 17).

**Decisions for you:**

- Who should hold `exams.approve` and `attendance.correct` at the pilot school (the defaults
  are principal, and principal + admin). The matrix is in `docs/permissions.md`.
- Whether the dashboard's defaulter rule (any balance past its due date) matches how the
  school talks about defaulters, or whether a minimum of days overdue should be the default.
- Whether the scheduled backup time (02:00) suits a PC that is switched off at night; if so,
  set it to a time in the school day (the status card shows when it last ran).
- Code signing for the installers before the pilot (SmartScreen warnings otherwise).

## User manual (PDF, English and Urdu)

### 2026-11-14 — The manual, its screenshots and its build
- Done: `docs/manual`: the whole manual in `manual.yaml`, English and Urdu side by side, laid
  out by `manual.typ` in the brand's colours with the logo (cover, part pages, chapter
  headings, edition chips, tips and warnings; Urdu right to left in Noto Nastaliq Urdu).
  Seven parts: getting started (install, setup wizard, settings, structure, staff), daily
  work (students, import, attendance, fees, examinations, reports, backups), the Standard
  modules, the school server and its clients, Madrasa Nexus (hub setup, head office
  console, a school joining), the parent app (at the school and on the phone), and the
  year-end rollover with a troubleshooting page. 137 steps, each with its own screenshot;
  the three that happen outside Madrasa (running an installer, deploying the hub,
  installing the APK) say so, and the build stops on any other step without one.
- `crates/manual` typesets both books with the Typst crates the API already uses (fonts
  embedded, nothing to install); `scripts/build-manual.sh` writes
  `Madrasa-User-Manual-EN.pdf` and `-UR.pdf`. Screenshots are kept as WebP and handed to
  the PDF as JPEG, which halves the size (about 17 MB a book).
- `scripts/manual-screenshots.sh` makes every screenshot again, in both languages, light
  mode: fresh copies of the demo school (Standard edition), an empty school for the setup
  wizard, the demo network on a hub and a hub before its first setup, the desktop app and
  the parent app from Vite, driven by Playwright (`docs/manual/tools`). Screens are found
  by their translated labels, so the same scenes work in Urdu.
- CI builds both PDFs on every push and keeps them as the artifact `madrasa-user-manual`;
  the Release workflow attaches them to the draft release (docs/RELEASING.md).
- Tested: `cargo test -p madrasa-manual` (the WebP to JPEG step); both PDFs built from the
  committed screenshots; every page looked at in both languages.
- Left: nothing. (2026-11-14: after the brand and working-offline pull requests were merged,
  every screenshot was made again, so the manual shows the brand and the connection badge.)
