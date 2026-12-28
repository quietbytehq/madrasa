# ADR 0015: Madrasa updates itself, and never leaves a school on a half-updated program

- Status: accepted (the plan; each stage below is ticked in `docs/TASKS-UPDATES.md` when it
  is built and tested)
- Date: 2026-12-28

## Context

Until now a school gets a new version by downloading an installer and running it. Nobody at
a school is told a newer version exists, nothing checks the records before or after, and a
client PC can end up on a different version from its school server without anyone
noticing.

What the code is like today, which the plan has to respect:

- **Versions.** A release is a tag `vX.Y.Z-label` (`v0.6.2-alpha`). The number `X.Y.Z` is
  what `Cargo.toml`, `tauri.conf.json` and the installers' file names carry; the whole tag
  without `v` is what a release build reports (`MADRASA_RELEASE`). Every release so far is a
  GitHub *pre-release*, made as a draft and published by hand.
- **Migrations run when the program starts**, before it answers anyone
  (`Database::open`). An older program refuses to start on a database a newer one has
  migrated. So a program and its database move together or not at all.
- **A backup file cannot be the automatic way back.** It is encrypted with the school's
  backup password, which Madrasa does not keep, and it is only restored into a database
  with exactly the migrations it was made with (ADR 0010).
- **Client PCs have no database.** They talk to the school server through a proxy on the
  client, which already asks the server's `/health` (and so its version) every two seconds
  and throws the version away. Nothing compares the two.
- **The window cannot be trusted with a decision.** Permissions are enforced by the API.
  The desktop shell's commands do not know who is signed in.
- **Installers.** Windows: NSIS, installed for the current user. Linux: AppImage and `.deb`.
  The program is one executable; the bundled PostgreSQL and all records are in the data
  folder, which installers do not touch.
- The hub is a container image, `ghcr.io/quietbytehq/madrasa-nexus:<tag without v>`,
  published when the tag is pushed.

`tauri-plugin-updater` 2.14 (read in source, not from memory) does the parts that should
not be written twice: it checks a manifest, downloads, verifies a minisign signature
against a public key, and installs (NSIS: runs the installer and leaves; AppImage: replaces
the file). Two things in it matter here. A signature made by `tauri build` or
`tauri signer sign --app-version` carries the version inside the signed part, and the
plugin can require the announced version to equal it (`requireSignedVersion`). And
`Updater::restore_update` builds an update from saved metadata without asking the network,
always with that requirement on. That is what makes "tonight" and "from a file" the same
code path as "now".

## Decision

### 1. Signed packages, one key, published by the Release workflow

- **The key** is a minisign key pair that the owner makes once
  (`pnpm --dir apps/desktop tauri signer generate`). The **public** key is committed, in
  the place Tauri reads it: `plugins.updater.pubkey` in
  `apps/desktop/src-tauri/tauri.conf.json`. The **private** key and its password are two
  GitHub Actions secrets, `TAURI_SIGNING_PRIVATE_KEY` and
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Neither is ever in the repository, a log or an
  artifact. `docs/RELEASING.md` says how, step by step, and what losing or leaking the key
  means.
- **Until the public key is committed, a build cannot update itself and says so**
  (Settings → Updates: "This build cannot check for updates"). With no key there is nothing
  to verify against, so nothing is accepted. This was the state of `main` until
  2026-12-28, when the owner made the key, added the two secrets and its public half was
  committed (minisign key ID `353745865B3A2B4C`). A unit test now fails when the committed
  value is empty or not a public key.
- **The Release workflow** signs the Windows installer, the AppImage and the `.deb`
  (`tauri signer sign --app-version X.Y.Z`), attaches each `.sig` beside its file, and
  writes the manifest `latest.json` (version, date, one entry per kind of install:
  `windows-x86_64-nsis`, `linux-x86_64-appimage`, `linux-x86_64-deb`) with our own script,
  not the action's built-in one. The reason: the script also runs in CI on every pull
  request, with a key made for that one run, and the result is verified there by the same
  code the app uses. The chain is tested before a tag ever depends on it.
- **Preflight, before anything is built:** if the secret is set, a probe file is signed
  and verified against the committed public key. A private key that does not match the
  committed public key stops the release; it would publish packages every install refuses.
  A tag whose number equals an already published release's number is refused too (two
  releases with one number cannot update from one to the other).
- With no secret, the workflow builds as before, attaches no manifest and says so in the
  run's notices. No install is then offered that release, which is the safe outcome.
- **What is verified, and where.** The plugin verifies every package against the built-in
  key before it is installed, and again from disk at the moment of installing.
  `requireSignedVersion` is on: a manifest cannot pair a new number with an older, validly
  signed package. Unsigned, wrongly signed, altered, or mislabelled packages are refused
  with a message that says which. The window has no permission to call the plugin; only
  the shell's own commands do.
- **Numbers, not labels, decide order.** `0.6.3-alpha`, `0.6.3-beta` and `0.6.3` are the
  same version to the updater; every release gets a new number (already the rule in
  `docs/RELEASING.md`). An install whose own version has a label is offered every
  published release; an install of a plain version is offered only plain releases. Drafts
  are invisible to everyone.
- **Finding the newest release.** `releases/latest` skips pre-releases, which is all there
  is today, so the shell asks GitHub's public API for the list of published releases
  (no account, nothing about the school sent; about one request a day), picks by the rule
  above, and hands that release's `latest.json` to the plugin. Release notes shown before
  installing are that release's text on GitHub.

### 2. Settings → Updates

- Shows this PC's version, how it was installed, the last check and its result.
- **Check now**; an **automatic daily check** that can be turned off (a setting of the
  school, audited like the others; on by default).
- When there is an update: version, date, the release notes, then **Install now**,
  **Tonight** (23:00 on this PC's clock; the package is downloaded and verified at once,
  so the night needs no internet) or **Later** (asked again after the next daily check).
- A notice in the app's frame tells everyone an update is waiting or how the last one
  ended. Only a person with the new permission **`updates.manage`** can check, choose or
  install. It is granted to Principal and Admin, by a migration for existing schools.
- **Enforced in the backend:** every shell command that changes anything takes the
  person's session and asks the API (`/api/v1/updates/permit`) before acting. On a client
  PC that question goes to the school server.
- An update planned for the night that could not run (Madrasa closed, PC asleep) is not
  run at the next start in the middle of a school day; the person is asked again.

### 3. Before: a verified backup. After: migrations, watched. If anything fails: back as it was

On the PC that holds the records (school server, or a PC on its own):

1. **Before anything is replaced**, a backup is made and checked (ADR 0010: restored into
   a temporary database and counted). The update does not start unless that check says
   *verified*. This file is the copy a person can restore by hand, with the backup
   password, if the PC itself is lost during the update.
2. A copy of the running program is kept in the data folder, and a small **journal**
   (`<data folder>/updates/journal.json`) records what is being attempted, by whom, and
   how far it got. Every start reads it.
3. The service is stopped cleanly, and the plugin installs the package.
4. **The new program, at its first start, does not migrate the live database blind.** It
   first makes a copy of the database inside PostgreSQL (`CREATE DATABASE … TEMPLATE`: no
   password needed, the exact old layout), then runs the migrations, then starts the
   service. Only when the service is up, and before it answers its first request, is the
   copy dropped and the journal closed (a change taken before that would be lost if the
   copy were put back afterwards).
5. **If the migrations fail, the service does not come up, or the PC loses power in the
   middle** (the next start finds the copy still there; the copy itself is the sign, the
   journal only adds who and why): the half-migrated database is
   dropped and the copy takes its place, the kept program is put back, Madrasa restarts as
   the old version and says plainly that the update did not happen, why, and that the
   records are as they were. The attempt and its outcome go into the audit log.
6. If the installer itself does not finish, the old program is simply still there; the
   journal lets it say so.

The automatic way back is the copy inside PostgreSQL, not the encrypted backup, for the
two reasons in the context. Both are made; they do different jobs.

**The guard is not only for in-app updates.** Any start that finds migrations to run on a
database with a school in it (a new installer run by hand, a `.deb` upgraded with apt)
takes the copy first and puts it back on failure. What only the in-app update adds is
putting the old *program* back by itself.

A client PC has no database: for it, an update is the verified package and the journal,
nothing else. Its offline queue is not touched.

### 4. Order between a school server and its client PCs

- The client's proxy keeps the server's version from the heartbeat it already makes.
- **A client is never offered a version newer than its server's.** A client's update is
  "the version my server runs", found by that number, not "the newest release".
- **A client older than its server** is told so, in the frame of the app, with the button
  to update for those who may; everyone else is told whom to ask. It keeps working.
- **A client newer than its server** (an installer run by hand, a server restored to
  before its update) is refused by its own proxy, in the backend: no request goes to the
  server and nothing queued is sent, until the versions agree. The screen says which PC
  to update.
- A school joined to a hub is told, before installing, when the hub is known to run an
  older version: the hub refuses records from a school with a newer layout
  (`hub_too_old`), so the hub is updated first.

### 5. Offline schools: "Install from file"

The same two files a release carries, the installer and its `.sig`, copied to a USB stick.
Settings → Updates → Install from file reads the version from the *signed* part of the
signature (never from the file's name), has the plugin verify the file against the built-in
key, and from there it is the same path: notes are not available offline, the choice of
now, tonight or later is, and so are the backup, the copy and the way back. A file for a
different kind of install, an older version, or (on a client) one newer than the server is
refused with the reason.

### 6. Windows, AppImage and `.deb`

- **Windows installer** and **AppImage** update themselves as above.
- **`.deb`**: a package installed by the system is replaced by the system, with an
  administrator's password, not by a program running as the user. Settings → Updates on a
  `.deb` install shows the new version, its notes and a **Download the new .deb** link to
  the release, with the one line to install it. The guard of §3 still protects the records
  when the new package starts. An apt repository (so that `apt upgrade` brings Madrasa) is
  described in `docs/RELEASING.md` as the path to take later; it is not built here.

### 7. Nexus hub

No automatic update. The hub asks the same public list of releases once a day and on
demand (`NEXUS_UPDATE_CHECK=off` turns it off, for a hub with no way out). When a newer
release is published, the console shows head-office administrators a notice with the
version, the notes and the exact commands (`docker pull
ghcr.io/quietbytehq/madrasa-nexus:<version>` and the Compose lines from
`docs/nexus/deploy.md`).

As built: `GET /api/nexus/v1/system/update` answers from what the hub already knows and
asks nobody; `POST /api/nexus/v1/system/update/look` is "Check now" (both `nexus.admin`).
The hub trusts the list of releases for the fact that an image exists (the Release
workflow pushes the image in the run that prepares the release, and a release is listed
only once published) and does not ask the registry. The tag in the command comes from
that list and is let through only if it could be the tag of an image, because a person
copies the command into a shell.

### 8. Stages, one pull request each

| Stage | What | Proven by |
| --- | --- | --- |
| 0 | This plan | — |
| 1 | Signing in the Release workflow, the manifest, the key's place and instructions; the plugin in the shell; refusing what is not ours; version order | Tests: unsigned, wrong key, altered, wrong version, wrong kind are refused; ordering and channel rules. CI signs with a throwaway key and verifies the result |
| 2 | The safety net in the server: permission, verified backup before, copy, watched migrations, way back, journal | Tests against PostgreSQL: no update without a verified backup; a failing migration, and a crash half-way, leave the records exactly as before |
| 3 | Settings → Updates in the desktop app: check, notes, now / tonight / later, from a file, the kept program put back, the `.deb` link | Shell and UI tests; the put-back tested on Linux and on the Windows runner |
| 4 | Order between server and clients, the hub-first warning | Tests of the proxy: newer client refused, older client prompted, client offered only its server's version |
| 5 | Hub console notice | Tests of the hub and the console |
| 6 | User guide (EN, UR) "Updating Madrasa", `TESTING.md`, spec | — |

## Consequences

- **The first version that can update itself is the first one released with a key.**
  Installs of 0.6.2 and earlier are updated once more by hand.
- **The owner holds a key that cannot be replaced quietly.** Lost: no install accepts
  another update; every school installs by hand once, with a build that carries a new
  public key. Leaked: someone else can sign packages installs accept; the same remedy,
  urgently. The instructions say to keep it in two places outside the repository.
- An update needs free disk space for one more copy of the database for a few minutes, and
  the account Madrasa uses must be allowed to create databases (the bundled PostgreSQL
  always is). Where it is not, the in-app update is refused before anything changes; a
  hand-run installer migrates unguarded, as today, and logs that it did.
- A checked backup rests as long as it works (ADR 0014), so "Install now" on a large school
  takes minutes before the installer appears. The screen says what it is doing.
- Checking for updates tells GitHub this PC's address and that it runs Madrasa, once a
  day, and nothing else. It can be turned off; "Install from file" needs no network.
- A client PC newer than its server stops working until the two agree. That is the point
  of the rule, and it is new behaviour for anyone who updated a client by hand first.
- **What will not be proven by tests here:** the Windows installer replacing a running
  Madrasa and coming back up, end to end, cannot be run in this repository's CI as a
  person would run it. The parts are tested (verification, the journal, the copy and the
  way back, the kept program put back on the Windows runner); the whole is a task for
  `TESTING.md`, to be done on a real Windows PC before a school relies on it.
- Not done here: sending the package from the school server to its clients over the LAN
  (each PC fetches from GitHub or takes the file from a stick); an apt repository;
  automatic update of the hub; macOS.
