# Releasing Madrasa Lite

Installers are built by GitHub Actions (`.github/workflows/release.yml`):

- **Tagged release**: push a tag `vX.Y.Z` on `main`. The workflow builds the Linux `.deb` and
  AppImage and the Windows NSIS installer with the bundled PostgreSQL, and creates a **draft
  pre-release** on GitHub with the files attached. Review the draft, edit the notes, publish.
  Once the update key is set up (below), the draft also holds a `.sig` file for each
  installer and `latest.json`.
- **Manual build**: run the "Release" workflow from the Actions tab (`workflow_dispatch`).
  It builds the same installers and uploads them as workflow artifacts (`madrasa-ubuntu-22.04`,
  `madrasa-windows-latest`) without creating a release.

Every CI run on `main` and on `m1-*`/`dev/*` branches also builds the bundles and keeps them as
artifacts (GitHub's default retention), so a build of any merged stage is available for a while.

Before tagging:

1. `cargo test --workspace`, `pnpm --dir apps/desktop test`, lint and type checks are green
   (CI enforces this).
2. Run `scripts/set-version.sh X.Y.Z` (the numeric part of the tag) and commit **all seven
   files it changes**: the workspace `Cargo.toml`, `Cargo.lock`, `package.json`, and
   `package.json` and `src-tauri/tauri.conf.json` of both `apps/desktop` and
   `apps/parent`. A unit test fails if the version files ever differ. `Cargo.lock` matters as much as the others: the
   Nexus hub image is built with `cargo build --locked`, which refuses a lock file that
   still names the old version (this is what broke the v0.4.0-alpha image). The script
   stops with an error if it cannot update the lock file; `scripts/check-lockfile.sh`
   checks it at any time.
   The Release workflow refuses a tag whose numeric part does not match `Cargo.toml` or
   whose `Cargo.lock` is out of date (its *Preflight* job, before anything is built), and
   passes the full tag (`0.1.3-alpha`) into the builds as `MADRASA_RELEASE`, which is what
   `/health`, `/system/features` and Help → About report. Builds without the variable
   report the plain Cargo version.
3. Update `docs/PROGRESS.md` with what the build contains and what to test by hand.

The Linux bundles are built on `ubuntu-22.04` so they run on Debian 12 and 13 and on Ubuntu
22.04 or newer (glibc 2.35); CI fails if the binary ever needs a newer glibc. Building on a
newer runner would silently raise that floor.
The `.deb` declares the libraries the program links (WebKitGTK 4.1, GTK 3, libsoup 3,
JavaScriptCore 4.1) and `libc6 (>= 2.35)` (`bundle.linux.deb.depends` in
`apps/desktop/src-tauri/tauri.conf.json`); CI installs the built package with apt in clean
Debian 12, Ubuntu 22.04 and Ubuntu 24.04 containers and fails if a library is missing. Every
other job runs on `ubuntu-24.04`, pinned rather than `ubuntu-latest`, so a runner image
change is a decision.

The installers carry **no code-signing certificate** for now; Windows SmartScreen and Linux
package tools warn about that. Code signing is tracked for a later milestone. This is a
different thing from the **update key** below, which is what an installed Madrasa checks
before it replaces itself.

## Pre-releases for testers (`vX.Y.Z-alpha`, `-beta`)

1. Merge what the build should contain into `main` **through a pull request, the version
   bump included**, and wait until CI is green on `main` before tagging. CI builds the
   Nexus hub image on every pull request and every push, the same way the Release workflow
   does, so a tag on a green commit will build. (v0.4.0-alpha was tagged a minute after a
   version bump pushed straight to `main`; CI on that commit failed in the image job, but
   the tag was already out.)
2. Write the notes in `docs/releases/<tag>.md` and update `TESTING.md` (the tester guide:
   install steps, sample data, tasks to try, how to report).
3. Tag `main` and push the tag; the Release workflow builds the installers and creates a
   **draft** pre-release with them attached:

   ```bash
   git tag -a v0.1.0-alpha main -m "Madrasa Lite v0.1.0-alpha"
   git push origin v0.1.0-alpha
   ```

4. On the draft release: paste the notes from `docs/releases/<tag>.md`, attach `TESTING.md`
   and the sample spreadsheets from `docs/testing/`, keep "pre-release" ticked, publish.

A tagged release also publishes the Nexus hub image to GitHub Container Registry as
`ghcr.io/quietbytehq/madrasa-nexus:<tag without v>` and `:latest`. If only the image job
fails, fix the cause, bump the version and tag again; do not move a tag that has been
pushed.

Tags and releases must be created by a person with push rights; the Claude Code cloud
session cannot create tags or releases (its GitHub proxy refuses those API paths), it can
only run the manual build (Actions → Release → Run workflow) that uploads the installers as
workflow artifacts.

## The update key: needed before installs can update themselves

An installed Madrasa only takes an update that was signed with the project's update key
(ADR 0015). The key has two halves:

- the **private key**, which signs. Only you have it. It is never in the repository, and
  reaches the Release workflow through two GitHub secrets;
- the **public key**, which checks. It is not a secret: it is committed in
  `apps/desktop/src-tauri/tauri.conf.json` (`plugins.updater.pubkey`) and built into every
  install.

**The key exists since 2026-12-28.** The owner made it and added the two secrets; its
public half is committed (minisign key ID `353745865B3A2B4C`). Builds from that commit on
carry it and take only packages signed with its private half. The steps below stay here
for the day the key has to be changed, and for anyone setting up a copy of the project.

Where one half is missing (a copy of the project without the secrets, say), the Release
workflow builds the installers without signatures and without `latest.json`, and says so
in a notice on the run; an install built without a public key says it cannot update itself
and accepts nothing.

The app's own side is built: Settings → Updates in the desktop app, the backup before an
update and the way back after a failed one, the order between a school server and its
client PCs, and the notice in the hub's console (`docs/TASKS-UPDATES.md` lists the stages;
the user guide's section "Updating Madrasa" describes it for a school). No real update has
yet been installed on a real PC: `TESTING.md` section 14 is that test, for the first
release that carries the key and the one after it.

Set the key up once:

1. On a computer you trust, in a checkout of this repository with `pnpm install` done, make
   the key. Choose a strong password when asked:

   ```bash
   pnpm --dir apps/desktop exec tauri signer generate -w "$HOME/madrasa-update.key"
   ```

   This writes two files outside the repository: `madrasa-update.key` (private) and
   `madrasa-update.key.pub` (public).
2. **Keep `madrasa-update.key` and its password safe, in two places, outside the
   repository.** If the key is lost, no install can ever be updated from inside the app
   again: every school installs one build by hand that carries a new key. If it leaks,
   someone else can make packages that installs accept; change the key at once (below).
3. In the repository's settings (Secrets and variables → Actions) add two secrets:

   | Secret | Value |
   | --- | --- |
   | `TAURI_SIGNING_PRIVATE_KEY` | The whole content of `madrasa-update.key` (one long line) |
   | `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | The password chosen in step 1 |

4. Put the content of `madrasa-update.key.pub` (one long line) into
   `apps/desktop/src-tauri/tauri.conf.json` as the value of `plugins.updater.pubkey`, and
   merge that through a pull request like any change. A unit test fails if the value is
   not a public key.
5. Run the Release workflow by hand once. In the *Preflight* job, the step *The update key*
   must say "The signing key matches the public key built into the app", and the run must
   have an artifact `update-manifest` holding `latest.json` with three entries
   (`windows-x86_64-nsis`, `linux-x86_64-appimage`, `linux-x86_64-deb`).

You can make the same check on your own computer, before touching the secrets (the key is
read from the environment and nothing of it is printed; needs `jq` and `minisign`):

```bash
TAURI_SIGNING_PRIVATE_KEY="$(cat "$HOME/madrasa-update.key")" \
TAURI_SIGNING_PRIVATE_KEY_PASSWORD='the password' \
UPDATE_PUBLIC_KEY="$(cat "$HOME/madrasa-update.key.pub")" \
scripts/check-update-key.sh
```

When the two halves are not a pair, the check names each by its **key ID**: sixteen
letters and digits that minisign writes into every public key and every signature so that
keys can be told apart. A key ID is public and gives nothing of the key away; the check
reads the secret's ID from a signature that key has just made, never from the key.

```
Key ID of the public key in tauri.conf.json: 353745865B3A2B4C
Key ID of the key in the secret (from a signature it just made): ...
```

To see which of your key files has which ID, look at the first line inside its `.pub`
file (the private key is in the file beside it, without `.pub`):

```bash
base64 -d "$HOME/madrasa-update.key.pub" | head -1
```

Then either put the private key of the committed ID into the secret, or commit the public
key whose ID the secret has. When the halves match, the check says the ID they share.

What the workflow does with the key:

- *Preflight* stops the release, before anything is built, when the private key in the
  secrets is not the pair of the committed public key (every install would refuse every
  package), when the password is wrong, or when the secrets are set but no public key is
  committed. It also stops a tag whose number an already published release carries:
  installs order versions by number alone, so `v0.6.3-beta` after `v0.6.3-alpha` would
  never be offered to anyone. Give every release a new number.
- Each *Build* job signs its installers (`scripts/sign-update.sh`): the Windows setup
  program, the AppImage and the `.deb`. The signature covers the file and the version
  number, and is attached to the draft release as a `.sig` file beside each installer.
  "Install from file" on an offline school's PC needs the installer **and** its `.sig`.
- *Update manifest* writes `latest.json` (`scripts/update-manifest.sh`) and attaches it to
  the draft. It names the package for each kind of install and carries its signature. An
  install finds a release's update through this file; a release without it is offered to
  no one.

On the draft release, leave the `.sig` files and `latest.json` where they are. **Publishing
the release is what offers it to schools**: installs never see a draft. A release published
as a pre-release with a label (`-alpha`, `-beta`) is offered to installs that carry a label
themselves; an install of a plain version is only offered plain releases.

The first release that carries the public key cannot be installed from inside the app by
anything older, because older builds have no updater: schools install that one by hand.

Nothing of the key is written to a log: the scripts take the key and its password from the
environment, never from a command line or a file in the repository. CI never has the key.
It makes its own for each run, signs that run's installers with it, and throws it away
with the runner; unit tests do the same.

### The `.deb`, and an apt repository later

A `.deb` install does not replace itself: files under `/usr` belong to the package system.
Madrasa shows such an install that a newer version exists, with a link to download the new
`.deb`, which is installed over the old one (`sudo apt install ./Madrasa_X.Y.Z_amd64.deb`).
The `.deb` is signed and listed in `latest.json` like the other two, so that "Install from
file" can check it.

The later path is an apt repository, so that `apt upgrade` brings Madrasa with the rest of
the system. It is not built. What it needs: a place to serve it (GitHub Pages will do), the
repository's index made by `reprepro` or `aptly` in the Release workflow, and its own
signing key (a GPG key, a third key beside the two above, added to each PC once with the
repository's line in `/etc/apt/sources.list.d/`). Until then the download link is the way.

### Changing the key

Only when it is lost or has leaked. Make a new key (step 1), replace both secrets, commit
the new public key, and release. Installs that carry the old public key refuse the new
packages, by design, so **every school installs that one release by hand** (the setup
program, the AppImage or the `.deb` over the existing install; data is kept). Say so at the
top of the release notes. From then on updates work again.

## The user manual (PDF)

The Release workflow also builds the user manual and attaches it to the draft release:
`Madrasa-User-Manual-EN.pdf` and `Madrasa-User-Manual-UR.pdf`. CI builds both on every pull
request and keeps them as the artifact `madrasa-user-manual`. The manual's text is in
`docs/manual/manual.yaml` (English and Urdu side by side) and its layout in
`docs/manual/manual.typ`; `scripts/build-manual.sh` typesets both books with the Typst
crates the API already uses, so nothing else needs installing.

The screenshots are committed under `docs/manual/screenshots/{en,ur}`. When screens change,
make them again before the release, from the demo school and the demo network, and commit
the result:

```bash
MADRASA_MANUAL_DATABASE_URL=postgres://postgres:postgres@localhost:5432/postgres \
  scripts/manual-screenshots.sh
scripts/build-manual.sh
```

The first needs PostgreSQL (it creates and drops databases named `manual_*`), Rust, Node with
`pnpm install` done, and Playwright's Chromium. A new step in the manual needs a screenshot
of its own: add it to `docs/manual/tools/scenes.mjs` and name it in the step (`shot:`); the
build stops on a step that has neither a screenshot nor `outside: true`.

## The parent app (Android)

The Release workflow also builds the parent app (`apps/parent`) as an Android package and
attaches it to the draft release: `madrasa-parent-<version>.apk` and a small
`…-SIGNING.txt` that says which key signed it. CI builds the same package on every pull
request and keeps it as the artifact `madrasa-parent-apk` (always with a test key), so a
change that would break the release build is seen before a release. A manual run of the
Release workflow builds the package and keeps it as an artifact.

The package holds the app for 64-bit and 32-bit ARM phones, Android 7.0 or newer.

### The signing key: needed before parents get the app

Android only installs signed packages, and only updates an app with a package signed by
**the same key**. Until a signing key is set up, the workflow signs with a throwaway key
made for that one build, names the file `…-testkey.apk` and says so in `SIGNING.txt` and
in the run's notices. Such a build is fine for trying the app. It must not go to parents:
the next release would have a different key, Android would refuse the update, and every
parent would have to remove the app and sign in again.

Set the key up once:

1. Make a keystore on a computer you trust (Java's `keytool`; choose a strong password
   when asked, and answer the name questions with the organisation's details):

   ```bash
   keytool -genkeypair -v -keystore madrasa-parent.p12 -storetype PKCS12 \
     -alias madrasa-parent -keyalg RSA -keysize 4096 -validity 10000
   ```

2. **Keep the file and its password safe, in two places, outside the repository.** If the
   key is lost, no update can ever be installed over the app parents already have. If it
   leaks, someone else can make packages that Android accepts as updates.
3. In the repository's settings (Secrets and variables → Actions) add four secrets:

   | Secret | Value |
   | --- | --- |
   | `ANDROID_KEYSTORE_BASE64` | The keystore file as one line of base64: `base64 -w0 madrasa-parent.p12` |
   | `ANDROID_KEYSTORE_PASSWORD` | The keystore's password |
   | `ANDROID_KEY_ALIAS` | `madrasa-parent` (the alias used above) |
   | `ANDROID_KEY_PASSWORD` | The key's password; leave it out when it is the same as the keystore's (it is, for a PKCS12 file made as above) |

4. Run the Release workflow by hand once and look at `SIGNING.txt` in the
   `madrasa-parent-apk` artifact: it must say "Signed with: the release key", and the file
   must have no `-testkey` in its name. Note the certificate's SHA-256: every later release
   must show the same one.

Nothing of the key is written to a log: the scripts pass passwords through the
environment, never on a command line, and the keystore is decoded into a temporary folder
that is removed when the step ends.

### Building it yourself

With the Android SDK and NDK, Java 17 and the Rust Android targets installed
(`rustup target add aarch64-linux-android armv7-linux-androideabi`):

```bash
pnpm install
scripts/build-parent-apk.sh
scripts/sign-apk.sh dist-apk/madrasa-parent-unsigned.apk dist-apk madrasa-parent-local
```

### Not done yet

- The package is offered as a file on the release page, to be installed by hand
  ("install unknown apps" must be allowed for the browser or file manager used). It is not
  on Google Play.
- No iOS build.
