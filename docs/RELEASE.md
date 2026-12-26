# Release plan (Windows and Linux)

Repository copy of the Notion page "Kế hoạch phát hành: npx (npm), winget,
Homebrew (12/11/2026)", updated 13/11/2026 with the owner's decision: **macOS
is not released and not verified**; only Windows x64 and Linux x64 ship.
**Confirmed channels (owner, 13/11/2026), for a new project:** GitHub Releases
and `cargo install --git` first (done with v0.1.1), then winget and npm/npx.
Homebrew is deferred until macOS ships or users ask; Scoop and AUR are not
planned.

**winget removed (owner, 13/12/2026):** Guinea Note no longer ships on
winget. The workflow job, `scripts/release/winget.py` and
`packaging/winget/` were deleted; earlier notes below that mention winget
are history.

**Update 14–15/11/2026 (Notion and owner):**
- Distribution standard (Notion, 14/11): end users never need Rust; each
  target is built once from the tag and every channel reuses the GitHub
  Release files. `cargo install --git` is a developer option only. A
  PowerShell installer is approved (after winget and npm); a Homebrew tap
  (Linux/WSL only) is in the backlog; crates.io is a proposal.
- **Linux paused (15/11):** Docker/WSL and the Linux build checks are paused.
  v0.1.2 is a **Windows-only** release; Linux x64 stays on v0.1.1 until the
  Linux build and gate run again.
- **GitHub Actions re-enabled (15/11), replacing D2's "no workflow":** one
  check-only workflow (`.github/workflows/ci.yml`: fmt, Clippy, tests on
  windows-latest and ubuntu-latest; GitHub-owned actions only, read-only
  token).
- **Automatic publishing (owner, 15/11, after v0.1.3):** merging to `main`
  publishes when the version is new (`.github/workflows/release.yml`, see
  [Automatic release](#automatic-release)). npm uses Trusted Publishing
  (OIDC, no stored token); winget uses wingetcreate with the `WINGET_TOKEN`
  secret once the first package is merged. Windows x64 only. v0.1.0–v0.1.3
  were released by hand with the [manual runbook](#manual-runbook).

## Channel status

| Channel | Status |
| --- | --- |
| GitHub Releases | **v0.5.0 is Latest for Windows x64 and Linux x64 musl** (26/12/2026). The tag points to `5ebec9c`. Both archives matched `SHA256SUMS` after a download from the release session. [Release](https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.5.0) · [Workflow](https://github.com/cmm-cmm/GuineaNote/actions/runs/51929392657) |
| `cargo install --git` | **Available from v0.1.1**: `cargo install --git https://github.com/cmm-cmm/GuineaNote --tag v0.1.1 --locked guineanote` (plus `guinea-agent`); verified from the tag in a clean `rust:1.98-bookworm` container and from GitHub on Windows. Git installs use the user's toolchain defaults (dynamic VC runtime on Windows, glibc on Linux) |
| winget | **Removed (owner, 13/12/2026).** The `release.yml` job, manifests and `winget.py` are gone. The submission [microsoft/winget-pkgs#480530](https://github.com/microsoft/winget-pkgs/pull/480530) from the `cmm-cmm` fork was never merged and is to be closed from that account |
| npm / npx `guinea-note` | **0.5.0 for Windows x64 and Linux x64.** `@cmm_cmm/guinea-note-win32-x64`, `@cmm_cmm/guinea-note-linux-x64` and the `guinea-note` launcher were published through npm Trusted Publishing with signed provenance. The launcher pins both platform packages at 0.5.0. [Release run](https://github.com/cmm-cmm/GuineaNote/actions/runs/51929392657) |
| Homebrew tap | Deferred (macOS is not released; few Homebrew users on Linux) |

The 0.5.0 release run (26/12/2026, 51929392657) published both GitHub
archives and all three npm packages in one pass, after Windows and Ubuntu CI
passed on the release commit. Before `main` moved, a dry run of the same
workflow on the release branch (51928121478) had built, tested and packed
both platforms. The release brings the smooth AI loading bar, prompts that
keep their context, a link between a prompt and its answer, and answers that
say when they are not whole. From the release session (Linux cloud
container), both archives matched `SHA256SUMS`, the Linux binaries print
0.5.0, every download link in `site/` works, and the registry serves
`guinea-note@0.5.0` pinning both platform packages at 0.5.0 (the launcher
showed a few minutes after the job; until then 0.4.4 from npm says it is the
latest). Cloudflare reported the website build of the release commit as
successful; the live pages were not opened, because the session's network did
not allow the host.

It is the first release that an official version could update itself to. The
published 0.4.4 did so on Linux and on GitHub's Windows and Ubuntu runners
(temporary workflow, 51931396127): the unpacked archive with `guinea --update`
(all three programs), `scripts/pty_update.py` (from the editor with unsaved
text, the command line, npm through a local registry, npm on Windows while
another Guinea Note runs), and a global install from the real npm registry.
Before the release, the local gate (fmt, Clippy, tests, site check) and the
PTY probes passed on Linux; a real AI model and a Windows terminal by hand
were not tried.

The 0.4.4 release run (23/12/2026, 51260510988) published both GitHub
archives and all three npm packages in one pass, after Windows and Ubuntu CI
passed on the release commit. It is the first release that updates itself
(F2 `check-update`, `guinea --update`), and it also brings every tab back as
it was, streams AI answers without flicker and closes several tabs at once.
A first run (51254776600, `eda1c3e`) stopped before publishing anything: on
Windows, `pty_recovery.py` found that Save As brought a cleared name back when
the folder list arrived late (fixed in #69). The website deploys on the push
to `main` whether or not the release run succeeds, so its direct download
links answered 404 until the second run published. From the release session
(Linux cloud container), both archives matched `SHA256SUMS`, the Linux
binaries print 0.4.4, the website (`/` and `/vi/`) shows v0.4.4 and its
download links work, and the registry serves `guinea-note@0.4.4` pinning both
platform packages at 0.4.4 (the launcher showed a few minutes after the job).
`scripts/pty_update.py` passed against the published release: an official
build labelled 0.4.2 found 0.4.4, checked it, replaced itself and reopened its
tabs, and `--update` did the same from the command line. Versions up to 0.4.3
have no update of their own: `npm install -g guinea-note@latest` from 0.4.3
was checked too, and a downloaded release is replaced by hand once. Before the
release, the local gate (fmt, Clippy, 600 tests, site check) passed on Linux,
with 39 PTY probes run on Linux; updating on Windows and a real AI model were
not tried by hand.

The 0.4.3 release run (22/12/2026, 51189458191) published both GitHub
archives and all three npm packages in one pass, after Windows and Ubuntu CI
passed on the release commit. A finished quick action answer can go back in
place of the text it read with Alt+Shift+A (F2 `ai-apply`, one Undo step,
refused when the original changed), sending a prompt again no longer
overwrites an answer you edited or saved, and global shortcuts work in a
full review. From the release session (Linux cloud container), the Linux
archive matched `SHA256SUMS`, its binary prints `guinea 0.4.3`, the
registry serves `guinea-note@0.4.3` pinning both platform packages at 0.4.3
(the launcher showed a few minutes after the job), and the website (`/` and
`/vi/`) shows v0.4.3. Before the release, the local gate (fmt, Clippy, 539
tests, site check) passed on Linux, with 20 PTY probes run on Linux (max
33 ms); the Windows archive was not run by hand, and the AI features were
tested only with unit tests and scripted servers, not a real model.

The 0.4.2 release run (22/12/2026, 51026225665) published both GitHub
archives and all three npm packages in one pass, after Windows and Ubuntu CI
passed on the release commit. While the AI answers, its tab now shows a
title for the phase (starting, thinking, answering) and a loading bar that
runs back and forth instead of re-rendering the growing text; the answer
renders once at the end, Ctrl+C in the Markdown or text view copies the
whole answer, and the review key hints keep Shift+F8 visible at 80 columns.
From the release session (Linux cloud container), the Linux archive matched
`SHA256SUMS`, its binary prints `guinea 0.4.2`, the registry serves
`guinea-note@0.4.2` pinning both platform packages at 0.4.2 (the launcher
showed a few minutes after the job), and the website (`/` and `/vi/`) shows
v0.4.2. Before the release, the local gate (fmt, Clippy, 535 tests, site
check) passed on Linux; no PTY probes were run locally, and the AI view was
tested only with unit tests and scripted servers, not a real model.

The 0.4.1 release run (22/12/2026, 51004334526) published both GitHub
archives and all three npm packages in one pass, after Windows and Ubuntu CI
passed on the release commit. The only change is that the AI answer streams
in the Markdown view again (in 0.4.0 the preview stayed empty until the
model finished). From the release session (Linux cloud container), the
Linux archive matched `SHA256SUMS`, its binary prints `guinea 0.4.1`, the
registry serves `guinea-note@0.4.1` pinning both platform packages at 0.4.1
(the launcher showed a few minutes after the job), and the website (`/` and
`/vi/`) shows v0.4.1. Before the release, the local gate (fmt, Clippy, 532
tests, site check) passed on Linux; no PTY probes were run locally, and the
streaming was tested only with unit tests, not a real model.

The 0.4.0 release run (22/12/2026) published both GitHub archives and all
three npm packages in one pass, after Windows and Ubuntu CI passed on the
release commit. It adds contexts for local AI, keeps the model's thinking
out of the answer tab (which opens as a Markdown preview), gives Save As the
folder browser, makes the Open and Save dialogs richer, and shows read and
write failures in red. The first run for 0.4.0 (50974181257, on `9c387da`)
stopped in `pty_smoke.py` on both platforms, which still waited for the old
typed-path Save As dialog; nothing was published and no tag was made. The
probes were updated (PR #51) and the second run published. From the release
session (Linux cloud container), the Linux archive matched `SHA256SUMS`, its
binary prints `guinea 0.4.0`, the registry serves `guinea-note@0.4.0`
pinning both platform packages at 0.4.0 (it showed after a few minutes),
and the website (`/` and `/vi/`) shows v0.4.0 with the contexts in the
Local AI section. Local AI was tested only against scripted servers, not a
real model.

The 0.3.1 release run (22/12/2026) published both GitHub archives and all
three npm packages in one pass, after Windows and Ubuntu CI passed on the
release commit. Local AI may now use a server on another computer on the
local network (private IPv4, 100.64/10, IPv6 fc00::/7, local names); public
addresses and names stay refused. From the release session (Linux cloud
container), the Linux archive matched `SHA256SUMS`, its binary prints
`guinea 0.3.1`, the registry serves `guinea-note@0.3.1` pinning both
platform packages at 0.3.1, and the website (`/` and `/vi/`) shows v0.3.1
with the new Local AI section. Before the release, the local gate (fmt,
Clippy, workspace tests, site check) passed on Linux; no PTY probes were
run, and local AI was tested only against scripted servers: no real model
and no second computer on a real LAN (the container has no private
address, so the LAN integration test skipped there).

The 0.3.0 release run (21/12/2026) published both GitHub archives and all
three npm packages in one pass, after Windows and Ubuntu CI passed on the
release commit. It adds local AI (Alt+Shift+R to a server on 127.0.0.1)
and the redesigned F9 Settings. From the release session (Linux cloud
container), the Linux archive matched `SHA256SUMS`, its binary prints
`guinea 0.3.0`, and the registry serves `guinea-note@0.3.0` pinning both
platform packages at 0.3.0. Before the release, the local gate (fmt,
Clippy, workspace tests) passed on Linux; no PTY probes were run, the
website was not checked from that session, and local AI was tested only
against a scripted server (no real model could be downloaded there).

The 0.2.4 release run (21/12/2026) published both GitHub archives and all
three npm packages in one pass, after Windows and Ubuntu CI passed on the
release commit. The only change is that crash-recovered tabs no longer carry
the "Recovered ·" label. From the release session (Linux cloud container),
both archives matched `SHA256SUMS`, the Linux binary prints `guinea 0.2.4`,
and the registry serves `guinea-note@0.2.4` pinning both platform packages
at 0.2.4. Before the release, the local gate (fmt, Clippy, workspace tests)
passed on Linux; no PTY probes were run and the website was not checked
from that session.

The 0.2.3 release run (21/12/2026) published both GitHub archives and all
three npm packages in one pass, after Windows and Ubuntu CI passed on the
release commit. From the release session (Windows 11), both archives
matched `SHA256SUMS`, the Windows binary prints `guinea 0.2.3` and answers
MCP `initialize`, `prompts/list`, `tools/list` and `resources/list`, and
`npx guinea-note@0.2.3 --version` prints `guinea 0.2.3` (npm served the
launcher about two minutes after the job). The website served 0.2.3 on `/`,
`/vi/` and `llms.txt` with the new prompt and Antigravity CLI content. Before
the release, the local gate (fmt, Clippy, 493 tests) and the PTY probes
`pty_smoke`, `pty_dialogs_reader`, `pty_tabs`, `pty_dialog_mouse` and
`pty_prompt` passed on Windows; `scripts/windows/verify.sh` was not run (a
game was using about 1.5 cores, so latency figures would not be valid), and
Linux was left to its own verifier.

The 0.2.2 release run (20/12/2026) published both GitHub archives and all
three npm packages in one pass, after Windows and Ubuntu CI passed on the
release commit. From the release session, both archives matched
`SHA256SUMS`, the Linux binary is static and prints `guinea 0.2.2`, and
`npm install guinea-note@0.2.2` installed a Linux binary identical to the
release one. The `guinea-note` Worker was redeployed right after the push
to `main`; the website host is outside the session's network, so the page
itself was not read. `scripts/windows/verify.sh` and the PTY probes were
not run.

The 0.2.1 release run (20/12/2026) published both GitHub archives and all
three npm packages in one pass, after Windows and Ubuntu CI passed on the
release commit. From the release session, both archives matched
`SHA256SUMS`, the Linux binary is static and prints `guinea 0.2.1`, and
`npm install guinea-note@0.2.1` installed a Linux binary identical to the
release one. The website host is outside the session's network, so its
deploy was not checked. `scripts/windows/verify.sh` was not run (no Windows
machine in the session); the Linux PTY probes passed on the release head's
features.

The 0.2.0 release run (19/12/2026) published both GitHub archives and all
three npm packages in one pass, after Windows and Ubuntu CI passed on the
release commit. From the release session, both archives matched
`SHA256SUMS` (zip 8.9 MB, tar.gz 10.3 MB), the Linux binary is static and
prints `guinea 0.2.0`, and `npm install guinea-note@0.2.0` installed a
binary identical to the release one (`guinea --version` prints
`guinea 0.2.0`). The Windows package took about 14 minutes to appear on the
registry, and the launcher job waited for it. The website deployed from
`main`: `/` and `/vi/` show v0.2.0 with the new AI prompts section.
`scripts/windows/verify.sh` was not run (no Windows machine in the
session); the full Linux PTY suite passed on the release head's features.

The 0.1.11 release run (19/12/2026) published both GitHub archives and all
three npm packages in one pass, after Windows and Ubuntu CI passed on the
release commit. From the release session, both archives matched
`SHA256SUMS`, the Linux binary is static and prints `guinea 0.1.11`, and
`npm install guinea-note@0.1.11` in a Linux container installed a binary
identical to the release one (`npx guinea --version` prints
`guinea 0.1.11`). The npm registry served the launcher about a minute after
the job. `scripts/windows/verify.sh` was not run (no Windows machine in the
session); the full Linux PTY suite passed on the round-8 head. The website
host is outside the session's network, so its deploy was not checked.

The 0.1.10 release run (16/12/2026) published both GitHub archives and all
three npm packages. Both npm platform binaries match the SHA-256 digests in
the public release manifest. On Windows, `npx guinea-note@0.1.10 --version`
prints `guinea 0.1.10`. The Windows and Ubuntu CI checks passed, and
all 30 executed steps of the local Windows gate passed. The peak PTY time
across the five latency and navigation reports was 21.24 ms. The system
clipboard probe was skipped.

The 0.1.9 release run (13/12/2026) published both GitHub archives and all
three npm packages in one pass; the launcher job waited until npm served
both platform packages, then kept both as optional dependencies. This is
the first release with npm on Linux. The annotated tag points to `3955e71`,
and the local Linux archive matched `SHA256SUMS` (binary SHA-256
`e11a1b9a…fae7`). The launcher printed `guinea 0.1.9` on Windows 11 and in
Debian 12, where other users could run `bin/guinea` after a root global install.
Windows PTY verification
(`scripts/windows/verify.sh`) was not run; Windows CI and the workflow's
Windows `pty_smoke` passed. The website served 0.1.9 on `/` and `/vi/`
right after the push to `main`.

The 0.1.8 release run (13/12/2026) published both GitHub archives, the
Windows npm package and the launcher in one pass. The Linux npm package was
deferred (unregistered) and winget skipped (`WINGET_TOKEN` unset). Windows
PTY verification (`scripts/windows/verify.sh`) was not run; Windows CI and
the workflow's Windows `pty_smoke` passed. The website deploy was not
checked from the release session.

The 0.1.7 release run (12/12/2026) published both GitHub archives, the
Windows npm package and the launcher in one pass. As with 0.1.6, the Linux
npm package was skipped (unregistered) and so was winget (`WINGET_TOKEN`
unset). Windows PTY verification (`scripts/windows/verify.sh`) was not run;
Windows CI and the workflow's Windows `pty_smoke` passed. The website deploy
was not checked from the release session (its host is outside the session's
network).

The 0.1.6 release run (12/12/2026) published both GitHub archives, the
Windows npm package and the launcher in one pass. The Linux npm package is
skipped until it is registered, and the winget job was skipped
(`WINGET_TOKEN` unset; `cmm-cmm.GuineaNote` not yet in winget-pkgs). Windows
PTY verification (`scripts/windows/verify.sh`) was not run for 0.1.6; the
owner accepted Windows CI (fmt, Clippy, tests) and the workflow's Windows
`pty_smoke` instead. The website deploy was not checked from the release
session.

The original 0.1.5 release run published both GitHub archives. The first
Linux npm package publication returned `E404`. The dedicated npm run then
published just the Windows package and launcher from the original artifact.
Winget remains in review. Both website locales serve 0.1.5.
[Original release run](https://github.com/cmm-cmm/GuineaNote/actions/runs/47052253386)

Evidence: `docs/diagnostics/release-0.1.4-gate/` (v0.1.4, Windows only),
`docs/diagnostics/release-0.1.3/` and `release-0.1.3-gate/`
(v0.1.3, Windows only), `release-0.1.2/` and `release-0.1.2-gate/`
(v0.1.2, Windows only), `release-0.1.1/` and `release-0.1.1-gate/` (v0.1.1),
`release-0.1.0/` and `release-0.1.0-gate/` (v0.1.0).

## Channel choice for a new project (13/11/2026)

Few channels, each maintained well: every channel adds work to every
release (publishing is automated since 15/11, but reviews and moderation are
not). Channels that need popularity or long reviews wait.

| Channel | Decision | Why |
| --- | --- | --- |
| GitHub Releases | **Now** | Source of every other channel; SHA-256 checked |
| `cargo install --git` | **Now** | No publishing; only README instructions |
| winget | **Removed** (owner, 13/12/2026) | Owner decision; the review never completed |
| npm / npx | **Next** | Reaches developers with Node; three packages per release, owner's 2FA login |
| Homebrew tap | Later | Linux/WSL only without macOS; an extra repository to update per release |
| .deb / .rpm assets | Later | When Linux users ask |
| crates.io + cargo-binstall | Later | Internal crates must be renamed (`guinea-core` is taken) |
| homebrew-core, Scoop Main | Later | Need popularity (about 75 / 500 stars) |
| Chocolatey, Nix, distro repositories | Later | Manual moderation or a package maintainer |
| Scoop (own bucket), AUR | Not planned | Removed by the owner |
| Snap, Flatpak, AppImage | Not planned | Desktop GUI formats; strict snaps cannot edit files outside home |

### Next steps

1. **Automatic release setup (owner, once):** on npmjs.com add a Trusted
   Publisher (GitHub Actions, `cmm-cmm/GuineaNote`, workflow `release.yml`,
   environment `release`) to `@cmm_cmm/guinea-note-linux-x64` once it is
   registered (`guinea-note` and `@cmm_cmm/guinea-note-win32-x64` have one).
   A missing Trusted Publisher affects its npm package only. The
   `WINGET_TOKEN` repository secret is no longer used and can be deleted.
2. **Linux:** resume Docker/WSL, run `scripts/linux/run.sh` and the musl
   build, then add the Linux build to `release.yml` (and its npm package).
3. Update the README install section only after each channel works.

Done: npm 0.1.2 and 0.1.3 released by npm and checked from the registry;
the elevated-save failure found by CI is fixed in 0.1.3.

## Artifacts

One build per target, published on GitHub Releases with `SHA256SUMS`; every
channel points at those exact files.

| Target | Archive | Channels |
| --- | --- | --- |
| `x86_64-pc-windows-msvc` (static CRT) | `guinea-<v>-x86_64-pc-windows-msvc.zip` | GitHub, npm |
| `x86_64-unknown-linux-musl` (static) | `guinea-<v>-x86_64-unknown-linux-musl.tar.gz` | GitHub, npm |

Each archive: `guinea`, `guineanote-agent`, `guineanote-mcp` (`.exe` on
Windows), `LICENSE`, `THIRD_PARTY_NOTICES.txt`, `README.md`. ARM64 builds are
added only after running on ARM hardware.

## Preparation status (R0)

| # | Item | Status |
| --- | --- | --- |
| R0.1 | Queue input during background jobs (research 09 P1) | **Done 13/11** — `pty_typeahead.py` |
| R0.2 | Re-verify Windows/ConPTY on the release commit | **Done 13/11** for dev; repeat on the tagged commit |
| R0.3 | Linux static musl build | **Done 13/11** — `scripts/release/linux-musl.sh`; runs on Debian 11/12, Ubuntu 22.04, Alpine 3.20; smoke probe passes with it |
| R0.4 | Windows static CRT | **Done 13/11** — `.cargo/config.toml`; imports only system DLLs (no `VCRUNTIME140.dll`, no `api-ms-win-crt-*`) |
| R0.5 | macOS | **Dropped** (not released) |
| R0.6 | Cargo metadata and third-party notices | **Done 13/11** — `repository`, `homepage`, `readme`, `keywords`, `categories`; `scripts/release/notices.py` (193 crates, offline) |
| R0.7 | README installation section and CHANGELOG | **Done 13/11** |

## Owner decisions (13/11/2026)

- **D1 — Visibility:** `cmm-cmm/GuineaNote` is **public** (with Code of
  Conduct, contributing guide, security policy, support page, issue and PR
  templates).
- **D2 — Where to build:** **by hand** — Windows on the maintainer's machine,
  Linux in the Debian 12 container (`scripts/release/linux-build.sh`).
  *Changed 15/11:* GitHub Actions runs the check-only CI workflow, and
  after v0.1.3 `release.yml` builds, tags and publishes new versions from
  `main` on GitHub-hosted runners (Windows x64 only for now).
- **D4 — Names:** npm `guinea-note` (launcher, unscoped); platform packages
  `@cmm_cmm/guinea-note-win32-x64` and `@cmm_cmm/guinea-note-linux-x64`
  (scoped since 15/11: npm refused the unscoped name as spam); the command
  stays `guinea`. (The winget name `cmm-cmm.GuineaNote` was dropped with
  winget on 13/12/2026.)
- **D5 — First version:** `v0.1.0`, published as a GitHub **pre-release**
  labelled preview.
- **D6 — Signing:** SHA-256 only for v0.1 (`SHA256SUMS`,
  `release-manifest.json`); SmartScreen may warn on browser downloads.

Channel order: GitHub Release first. The npm packages are prepared from the
published archives (`packaging/`).

## Automatic release

`.github/workflows/release.yml` runs on every push to `main`:

1. **plan** reads `[workspace.package] version` from `Cargo.toml`. If the tag
   `vX.Y.Z` exists, the run stops (merges without a version bump publish
   nothing). Otherwise `scripts/release/notes.py` requires a
   `## [X.Y.Z]` section in `CHANGELOG.md`.
2. **check** calls `ci.yml` (fmt, Clippy, tests on Windows and Linux).
3. **build-windows** (`windows-latest`) and **build-linux** (`ubuntu-latest`)
   run in parallel: Windows builds with `--locked`, checks PE imports
   (`pe_imports.py`: no C runtime DLLs), `--version` and `pty_smoke.py`;
   Linux installs `musl-tools` and `x86_64-unknown-linux-musl`, runs
   `scripts/release/linux-musl.sh` (static linkage + `--version`) and
   `pty_smoke.py`.
4. **package** (`ubuntu-latest`) downloads both binary sets, generates
   third-party notices (`notices.py`), packs both archives with `package.py`,
   checks `SHA256SUMS` and static Linux archive extraction, stages both npm
   platform packages (`@cmm_cmm/guinea-note-win32-x64`,
   `@cmm_cmm/guinea-note-linux-x64`) plus `guinea-note` (`npm.py`) and release
   notes (`notes.py`), and uploads them
   as the `release-X.Y.Z` artifact. (Note: npm Trusted Publishing needs a
   Trusted Publisher entry for `@cmm_cmm/guinea-note-linux-x64` as well.)
5. **publish** (environment `release`) creates the annotated tag on the
   commit, the GitHub Release (Latest) with the archives, `SHA256SUMS` and
   `release-manifest.json` and downloads them anonymously to re-check the sums.
6. **publish npm** runs one job per package through Trusted Publishing.
   The launcher waits (up to 10 minutes) for the matching platform packages
   to become visible on npm and is repacked without any that npm does not
   serve (an unregistered package, or one whose publish failed), so it never
   pins a missing version; on that platform it then points to the GitHub
   release. Automated releases skip an unregistered Linux package. The
   Windows package and launcher can publish while Linux is deferred.

The website is not part of this workflow: Cloudflare **Workers Builds**
(trigger "Deploy default branch" on the `guinea-note` Worker, connected to
this repository) runs `npx wrangler deploy` on every push to `main`, so a
release merge updates https://guineanote.konexforge.com/ too. No Cloudflare
token is stored in GitHub. Build history: Cloudflare dashboard, Workers &
Pages, `guinea-note`, Deployments.

Installed copies update from what this workflow publishes: unpacked releases
read `releases/latest/download/release-manifest.json` (names, SHA-256 of the
archives and of the files in them) and npm installs read
`registry.npmjs.org/guinea-note/latest`. Keep the asset names, the manifest
fields and the archive layout, or older copies cannot update. The build jobs
set `GUINEANOTE_OFFICIAL_BUILD=1`; without it a program never replaces itself.

Every publish step skips what already exists, so "Re-run failed jobs" is
safe. **Run workflow** with `dry_run` (the default) builds and checks any
branch without tagging or publishing.

### Publish selected npm packages for an existing release

Dispatch the same `release.yml` workflow on `main` with `dry_run=false`,
the released version and the run ID that produced its `release-X.Y.Z`
artifact. Choose `windows-and-launcher`, `windows`, `launcher` or `linux`.
The jobs compare the staged release manifest with the public one and
publish the selected tarballs. They skip versions already visible on npm.

```sh
gh workflow run release.yml --ref main -f dry_run=false \
  -f npm_version=0.1.5 -f npm_source_run=47052253386 -f npm_target=windows-and-launcher
```

**First Linux publication (by hand, once).** Trusted Publishing cannot
create a package, so `@cmm_cmm/guinea-note-linux-x64` must first be
published by an npm maintainer of `@cmm_cmm`; until then the workflow defers
it (`--defer-unregistered-linux`) and launchers leave it out. Prepared
13/12/2026 for 0.1.8:

1. Restage from the public 0.1.8 archives with the fixed `npm.py` (the
   release artifact's Linux tarball has `bin/guinea` without the executable
   bit): `gh run download 49061227425 -n release-0.1.8`, check `dist/` with
   `SHA256SUMS`, then `python -X utf8 scripts/release/npm.py --tag v0.1.8
   --dist <artifact>/dist --out <folder>`. The binary is the release file
   (SHA-256 `db89082e…feba`); only its mode differs from the artifact.
2. Checked in `node:22-bookworm-slim` (Debian 12): local install and a
   global install by root used by another user both print `guinea 0.1.8`
   (the artifact tarball fails the second case with `EACCES`).
3. Owner: `npm login`, then `npm publish
   cmm_cmm-guinea-note-linux-x64-0.1.8.tgz --access public` (npm may ask
   for a one-time password or a browser confirmation).
4. On npmjs.com add the same Trusted Publisher as for the other packages
   (`cmm-cmm` / `GuineaNote` / `release.yml` / environment `release`, only
   "Allow npm publish").

Done 13/12/2026: the owner published it (npm asked for a browser 2FA
confirmation, so it ran in an interactive terminal). npm served
`0.1.8` as `latest` about a minute later (shasum `e0d6af82…75c6`, next to
npm's `0.0.0-stage` placeholder). Installed from the registry in Debian 12,
`bin/guinea` is `-rwxr-xr-x`, matches the release binary
(`db89082e…feba`) and prints `guinea 0.1.8` for a non-root user of a root
global install. Step 4 done the same day: `npm trust list
@cmm_cmm/guinea-note-linux-x64` (after a browser 2FA confirmation) shows
type `github`, repository `cmm-cmm/GuineaNote`, file `release.yml`,
environment `release`, permissions `publish, stage publish` (stage publish
is always allowed). The next release publishes all three packages through
Trusted Publishing, and its launcher keeps the Linux dependency.

The 0.1.8 launcher was published without the Linux dependency, so
`npx guinea-note` works on Linux from the next release on: its workflow
publishes the Linux package through Trusted Publishing and the launcher
keeps the dependency once npm serves it. (0.1.5 is the last launcher that
pins the Linux package unconditionally; on Linux it stops with a message
that links the release.)

To release: on `dev`, bump the version (`Cargo.toml`, `Cargo.lock`), add the
CHANGELOG section, update the website (`site/index.html`, `site/vi/index.html`,
`site/llms.txt`, `site/llms-full.txt`: version, dates and download links;
checksums are not written there, the pages compare with `SHA256SUMS`; CI's `scripts/site/check.py` fails until the version matches), run the local gate (`scripts/windows/verify.sh`; latency
rules apply), then fast-forward `main` to `dev` and push. Afterwards record
the channel status (step 7 below) and check npm.

## Manual runbook

Used for v0.1.0–v0.1.3, and as the fallback when the workflow cannot run.

1. On `dev`: version and CHANGELOG; `cargo fmt --check`, Clippy `-D warnings`,
   `cargo test --workspace`; `bash scripts/windows/verify.sh` and
   `bash scripts/linux/run.sh` sequentially with the latency gate.
2. Fast-forward `main` to `dev`, annotated tag `vX.Y.Z`.
3. Build both targets from the tag with `--locked`: Windows in a clean
   worktree of the tag (`git worktree add target/release-wt vX.Y.Z`), Linux
   with `bash scripts/release/linux-build.sh vX.Y.Z`. Generate notices
   (`scripts/release/notices.py`), pack with `scripts/release/package.py`
   (archives, `SHA256SUMS`, `release-manifest.json`), then check the unpacked
   archives: Windows `objdump -p` imports and `pty_smoke.py --binary`, Linux
   `bash scripts/release/linux-check.sh vX.Y.Z target/dist/vX.Y.Z`.
4. Push `main` and the tag; `gh release create` (pre-release while 0.x
   preview) with the archives, `SHA256SUMS` and `release-manifest.json`;
   download anonymously and re-check `SHA256SUMS`.
5. (Removed 13/12/2026: winget.)
6. npm: `python -X utf8 scripts/release/npm.py --tag vX.Y.Z` stages the
   platform packages from the archive binaries (same SHA-256) and the
   `guinea-note` launcher; test `npx` from the staged tarballs on both OSes,
   then `npm publish` platform packages before the launcher.
   The launcher README is README.md at the tag (same text and layout as
   GitHub, relative links made absolute at the tag), and its description and
   keywords match the GitHub repository; npmjs.com shows the README of the
   latest published version, so it changes only with a new npm version.
7. Record channel status here, in IMPLEMENTATION_STATUS and in Notion.

Windows-only release (as v0.1.2): `package.py` without `--linux-dir`; `npm.py`
then stages only the Windows package and the launcher README lists the
missing platform; README download commands keep Linux on the last Linux
release.

Rollback: never overwrite a published asset; publish a patch version
(`npm deprecate` + dist-tag).
