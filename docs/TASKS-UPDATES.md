# In-app updates

Goal: a school is told when a newer Madrasa exists and can install it from inside the app,
safely: only packages signed with the project's key, a checked backup before, the records
put back exactly as they were if anything goes wrong, and client PCs never ahead of their
school server. The hub's console says when a newer image exists.

The design is in `docs/adr/0015-in-app-updates.md`. Read it first.

## How to work

- One pull request per stage, from the latest `main`, CI green, merged. **Never tag.**
- The signing key is the owner's. Never make one for the project, never put a key, a
  password or a `.key` file in the repository, a log or an artifact. Tests and CI make a
  throwaway key for the one run.
- Tick a task only when it is built and its tests pass. What cannot be tested here (a real
  Windows PC, a real release) is written under "Not proven" in `docs/PROGRESS.md` and as a
  task in `TESTING.md`, never ticked on faith.

## Stage 0: the plan

- [x] ADR 0015, this checklist, a note in `docs/PROGRESS.md`.

## Stage 1: signed packages, and refusing what is not ours

- [x] `tauri-plugin-updater` in the desktop shell; `plugins.updater` in `tauri.conf.json`
      with `requireSignedVersion` and an empty `pubkey` until the owner commits theirs; no
      updater permission for the window.
- [x] `crates/core/src/update.rs`: versions (numbers decide, labels do not), which releases
      an install is offered, picking the newest. Tests.
- [x] The shell verifies a package through the plugin (online metadata, or a file with its
      `.sig`). Tests: unsigned, signed with another key, altered after signing, version in
      the manifest different from the signed one, a package for another kind of install,
      no key built in: all refused, each with its own message. A good package is accepted.
- [x] Release workflow: preflight (the secret's key matches the committed public key; the
      number is new), signing of the three installers, `.sig` files attached,
      `latest.json` written by `scripts/update-manifest.sh` and attached.
- [x] CI: the desktop build signs the real installers with a throwaway key (Linux and
      Windows), writes the manifest, and checks each signature with `minisign`; in the Rust
      job a test runs the same scripts and has the app's own code verify what they made.
- [x] `docs/RELEASING.md`: making the key, the two secrets, committing the public key,
      what losing or leaking it means, the apt repository as the later path for `.deb`.

## Stage 2: the safety net

- [x] Migration 0034: permission `updates.manage` for Principal and Admin of existing
      schools; `backup_runs.trigger` accepts `pre_update`; the audit log accepts
      `program_update`. Tests.
- [x] `updates.manage` in `crates/core` permissions and `docs/permissions.md`. (There is
      no roles screen in the desktop app to add it to.)
- [x] A backup made for an update is waited for until checked; anything but *verified*
      refuses the update. Tests.
- [x] Guarded migrations (`crates/db/src/guard.rs`): a copy of the database first, put
      back if a migration fails, the service does not come up, or the start is cut short;
      used by every start that has migrations to run. Tests: a failing migration and a
      cut half-way leave layout, rows and counts as before; the same on the bundled
      database.
- [x] The journal (`<data folder>/updates/journal.json`) and what every start does with
      it. Tests for each point it can be cut at.
- [x] Routes: `GET /api/v1/updates/permit`, `GET`/`PUT /api/v1/updates/settings`,
      `POST /api/v1/updates/prepare`; in `authz.rs` and `docs/permissions.md`.
- [x] The attempt and its outcome in the audit log.
- [x] A start that could not update says so in the window, in plain words.
- [x] `scripts/upgrade-test.sh` checks that no copy is left and that journal and audit
      log say "done".

## Stage 3: Settings → Updates

- [x] Shell commands: status, check now, choose (now, tonight, later), cancel, install from
      file, acknowledge; each change asks the API for the permit first.
- [x] Daily check (on by default, can be turned off), release notes from the release.
- [x] Download, verify, keep for the night; install through the plugin; restart.
- [x] The running program kept before, and put back when the new one cannot bring the
      records up. Tested on Linux and on the Windows runner.
- [x] `.deb`: the new version, its notes and the download link, no install.
- [x] UI: the Updates card, the notice in the frame, the dialog with the notes and the
      three choices, progress and outcome messages. English and Urdu. Tests.
- [x] The fake shells of the browser tests and the manual's screenshots know the new
      commands.
- [x] Where no copy of the records can be made (an external database whose account may
      not create one), the update is refused before the backup, with the reason.

## Stage 4: order

- [x] The client's proxy keeps the server's version from its heartbeat and reports it.
- [x] A client newer than its server is refused by its proxy; nothing queued is sent. Test.
- [x] A client older than its server is prompted; offered exactly its server's version,
      online or from a file. Tests.
- [x] A school joined to a hub with an older version is told before installing.

## Stage 5: the hub

- [x] The hub checks published releases daily and on demand; `NEXUS_UPDATE_CHECK=off`.
- [x] `GET /api/nexus/v1/system/update` for `nexus.admin`; the console's notice with the
      `docker pull` command and the Compose lines. Tests. `docs/nexus/deploy.md`.

## Stage 6: for the people who use it

- [x] `docs/user-guide/en.md` and `ur.md`: "Updating Madrasa" (section 6a).
- [x] `TESTING.md`: what a person tries by hand, Windows first (section 14, tasks 119 to
      133).
- [x] `docs/spec.md` (§20), `docs/SECURITY.md` (§4.6, §4.8, risks 13, 16, 17),
      `docs/urdu-review.md`, `docs/PROGRESS.md` with what is proven and what is not.
- [ ] Not done: a chapter in the PDF manual (`docs/manual`). Every step there needs a
      screenshot made by `scripts/manual-screenshots.sh`; the shell the tool uses already
      answers the update commands.

## The owner's key

- [x] The owner made the update key and added the two secrets (2026-12-28).
- [x] Its public half is in `tauri.conf.json` (`plugins.updater.pubkey`); the unit test
      that reads it no longer accepts an empty value.
