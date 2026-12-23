# File safety

Current policy: 2026-11-10. Native Windows tests exist; Unix-specific metadata
behavior is cross-compiled, not runtime-certified on this host.

## Reads and exact bytes

Text is edited as UTF-8 and saved back in the file's own encoding. Detection:
a UTF-16 LE/BE BOM opens as UTF-16; otherwise strict UTF-8 (optional BOM);
otherwise, without NUL bytes, Windows-1252, which maps every byte (the five
undefined ones to C1 controls), so an unchanged save writes the same bytes. F2
Encoding reopens the file with another encoding (UTF-8, UTF-16 LE/BE,
Windows-1252/1258/1250/1251, Shift_JIS, GB18030, Big5, EUC-KR) or saves it with
one. Decoding is strict: malformed input (an unpaired UTF-16 surrogate, an odd
UTF-16 length, an invalid multibyte sequence) and decoded NUL refuse the file;
nothing is replaced with U+FFFD. Saving encodes strictly too: a character the
encoding cannot hold refuses the save before anything is written, and the
dialog offers to save as UTF-8. UTF-16 is always written with its BOM. The
conflict fingerprint covers the encoded bytes on disk. Recovery drafts store
UTF-8 text and record a non-UTF-8 encoding (`encoding` in the header, absent for
UTF-8 so older releases still read UTF-8 drafts). Find in Files still reads
UTF-8 only. Legacy bytes that happen to be valid non-NUL UTF-8 open as UTF-8;
F2 Encoding is how to read them otherwise.
Original LF, CRLF, bare CR and mixed ending bytes remain in the rope. Controls
are rendered safely. No normalization is performed on save; line endings
change only through the explicit, undoable F2 `eol-lf` / `eol-crlf` command.

Parent directories resolve first; final symlink/reparse and non-regular files
are refused, including Windows alternate-stream path syntax. The final handle
uses NOFOLLOW/OPEN_REPARSE_POINT. The I/O adapter captures volume+file-index on
Windows or dev+inode on Unix, compares metadata around streaming reads, and
rechecks that the path still names that object. Files up to 128 MiB are read
whole (at most limit+1 bytes, to detect growth), checked in the same order as
before (size, UTF-16 BOM, NUL, strict UTF-8) and built on several threads; the
extra copy is released once the document is built. Larger files stream through
a 64 KiB buffer into Ropey's strict UTF-8 builder. Both paths hash the original
BOM+payload with XXH3-128 (the conflict fingerprint; it detects changes, it is
not a security hash) and a test requires them to agree on text, size, hash and
errors.
Above the default 10 MiB threshold requires explicit confirmation; this is not
a bounded-memory large-file backend. Missing paths are created only on save.

Find in Files only reads. It goes through the same strict UTF-8 check (NUL
means binary; invalid UTF-8 is skipped, never converted), reads at most
16 MiB per file, never follows symlinks or reparse points, skips the
credential names the Agent policy refuses, and refuses UNC/network folders so
a search cannot make Windows contact another machine. Tabs already open are
searched from their in-memory snapshot instead of the disk.

## Save protocol and metadata

1. Reject readonly buffers/targets, unrelated existing Save As destinations,
   deleted or externally changed originals, links and hard-linked destinations.
   Hard links require Save As rather than silently breaking other names.
2. Pin a regular handle and verify identity, size, modification time and the
   streamed XXH3-128 content hash (SHA-256 before 0.1.6). A replacement object
   with identical bytes/time is still a conflict. F10 file details read the file
   again on a worker and show its SHA-256 and whether it still matches the last
   open/save.
3. Create a same-directory named temp with private initial permissions. Apply
   existing metadata before copying original/edited bytes. On Windows std file
   copy retains alternate streams, then only the temporary main stream is reset.
   Stream snapshot chunks plus BOM through a 64 KiB writer and hash the output.
4. Preserve supported metadata again, flush, sync the temporary file, and fully
   revalidate the destination immediately before commit. Windows validation
   handles are dropped immediately before persist to avoid sharing conflicts.
5. Persist existing files or persist_noclobber for a new destination. Never
   delete an original as a fallback. Update fingerprint/savepoint only on commit;
   owner merges metadata without losing edits made during background saving.
6. Unix directory sync failure after replacement is a post-commit warning.
   It must not be reported as if the original remained unchanged.

Windows preservation copies owner/group/DACL, protecting the effective copied
DACL against accidental inherited grants; inheritance flags may therefore
change. ADS byte preservation and protected owner-only ACLs are tested natively.
SACL/audit entries, encryption, compression and every filesystem attribute are
not guaranteed. Unix requires matching owner/group or refuses replacement;
visible extended attributes and Rust permissions are copied through handles.
Hidden/privileged attributes and ACL variants need native validation. Any
reported preservation failure aborts before replacing the original.

Injected failures at create/partial-write/flush/sync/pre-replace retain original
bytes and dirty/history state. Tests also cover real Windows sharing violations,
ACL-denied temp creation, same-content identity replacement, hard links and
byte-exact BOM/Unicode/mixed-ending streaming boundaries. A parent kills/reaps a
child save at all five pre-commit barriers. These tests do not interrupt the OS
replacement syscall or simulate actual disk exhaustion/power loss.

Atomicity/durability depend on OS/filesystem. Identity and full revalidation
reduce detectable races but do not provide filesystem compare-and-swap. A hostile
writer can still change a path after the final check, and ancestor-directory
races/network filesystems are outside this guarantee. File locking is advisory
for recovery sessions, not an exclusion lock against every external file writer.

## Session

`session.toml` (format version 2) holds: absolute UTF-8 paths of
the open file tabs (at most 64), each caret as 0-based line and grapheme column,
each tab's place and the active tab. It never contains document text; dirty
content is protected only by recovery drafts. Version 1 readers (0.1.11 and
earlier) still read the `files` list and ignore the rest.

It is written on exit and also while the editor runs, on a worker: within
about a second of a tab opening, closing, being saved or getting its first
draft, and at most every 10 s when only carets moved. A closed terminal
window, a killed process or a crash therefore reopens the same tabs as a
normal exit, with the text of the last recovery checkpoint. Nothing is written
while the previous session is still reopening; quitting then keeps what had
not arrived yet in its place.

What makes a tab more than its text is stored with it (`[files.tab]`,
`[drafts.tab]`, absent when there is nothing to say): the view (split or
review), the number or name of a tab without a file, the variable values of an
AI prompt tab (as plain text, up to 256 KiB a tab, else none) and, for an AI
answer, its name, model, prompt tab and whether it was edited since it came.
The model's thinking is never stored. A new file nothing was typed in yet (a
blank prompt) is stored with `new = true` and reopens as that blank tab; one
whose text was discarded on quitting does not come back.

With several windows the last one to write decides which clean files reopen.
Every other window's unsaved tabs stay named (as long as their drafts exist),
so they come back on their files whichever window quits last.

Hot exit (`hot_exit = true`, the default; F9 Settings): quitting with unsaved
tabs writes every unsaved tab as a recovery draft (the same private,
checksummed format) synchronously, then stops recovery without discarding.
`session.toml` names each kept draft (`[[drafts]]`: draft path, the file it
edits, its place and that file's fingerprint when the edits began). The next
launch, with or without file arguments, matches recovered drafts by draft path
and reopens them as unsaved tabs on their files, in their places; without
file arguments the tabs and active tab come back in order. The fingerprint
keeps the save conflict check: Ctrl+S refuses to overwrite a file changed
since. If any draft cannot be written (quota, size above 64 MiB, I/O error)
nothing is stopped and the save question appears with the reason. Drafts not
named by the session (a lost or damaged session) still come back as
recovered drafts (see Crash recovery). Hot exit needs `session` and `recovery`. The file is replaced atomically (temporary file in the
same folder, sync, rename). Location: GUINEANOTE_SESSION; else a sibling of an
explicit GUINEANOTE_PREFERENCES; else %LOCALAPPDATA%/GuineaNote/session.toml on
Windows and $XDG_STATE_HOME/GuineaNote/session.toml (or
~/.local/state/GuineaNote/session.toml) on Unix.

`recent.toml` beside it (format version 1) lists the last 20 files opened or
saved, newest first: absolute UTF-8 paths only, never text. It is written the
same way on a normal exit, and only when the list changed. Entries another
instance stored meanwhile are kept after this run's own, and entries removed
here stay removed. When the recent list is shown, files are checked for
existence on a worker. UNC and device paths are never checked, so the list
cannot make Windows contact another machine. `session = false` turns this
list off too.

Only a launch without file arguments reopens its files (kept unsaved tabs
come back either way). Missing, unreadable or damaged
sessions restore nothing; vanished or unreadable files are skipped and counted; a caret past
the end of a changed file falls back to the start of its line or the document.
Opening goes through the same strict loader, size confirmation and conflict
checks as Ctrl+O. `session = false` disables both reading and writing.

## Crash recovery

Enabled by default; set recovery = false in explicit TOML to disable it.
A separate worker captures dirty source tabs after changes: at most once per
second while the changed drafts total up to 1 MiB, then less often in
proportion to their size, up to every 30 s at 64 MiB (the largest draft
accepted). Each checkpoint rewrites, hashes and syncs every changed draft in
full, so this bounds the background writes of a large edited file (64 MiB once
a second was about 4 GB a minute). The edits that can be lost in a crash grow
the same way: about 1 s for small files, up to 30 s for a 64 MiB file. It
commits private, versioned, SHA-256-checked snapshots. It never writes the
source path. Windows root defaults to %LOCALAPPDATA%/GuineaNote/recovery;
Unix uses $XDG_STATE_HOME/GuineaNote/recovery or ~/.local/state/GuineaNote/recovery.
GUINEANOTE_RECOVERY_DIR overrides the root. An explicit GUINEANOTE_PREFERENCES
uses a sibling recovery directory for isolated environments.

Directories/files are owner-only (Unix 0700/0600; protected owner-only Windows
DACL); foreign owners, symlinks and reparse points are refused. On Windows the
owner may be the current user or the default owner of the process's new files
(the Administrators group in an elevated session; read from a probe file). Snapshots are
plaintext local drafts and may contain secrets. OS session locks prevent opening
a live editor's records. Inactive sessions are claimed until checkpoint handoff.

Each record preserves strict UTF-8 content, BOM, selection, native source-path
provenance and optional original fingerprint. Checksum/schema/size validation
precedes recovery. Original files are never automatically overwritten or merged,
even if externally changed. A draft the session names reopens on its file with
the fingerprint from when its edits began, so Ctrl+S refuses a file changed
since. A draft the session does not name opens as an independent dirty tab with
no save destination: Ctrl+S asks for a new path; deliberate Save As is required,
and F10 shows provenance. The exception is a draft whose file does not exist
(it was never written): it reopens on that path, and saving refuses to
overwrite a file that appears there meanwhile. A draft of a `*.prompt.md` file
is a prompt tab either way. Agent policy applies to recovered secret/out-of-workspace provenance,
including across repeated crashes and Save As metadata changes.

Limits: 64 MiB payload per draft, 256 MiB aggregate store, 128 managed records /
scanned sessions. Header max 16 KiB; quota includes conservative header overhead.
One failed/oversized draft does not starve other tabs. Existing checkpoints are
retained on failure; corrupt/unknown leftovers are retained with a warning.
Explicit clean/closed records free space before quota evaluation. No automatic
old-draft deletion is used to make space. Storage failure warns to save manually.

Only a successful new checkpoint retires its previous recovered origin. A crash
between that commit and the origin's removal leaves two identical checkpoints;
on the next start drafts with the same source, BOM and bytes are offered once
and the identical copy is deleted (the survivor stays on disk). Different drafts
of the same file are never merged. Normal
quit after deliberate save/discard removes acknowledged drafts. A quick quit
before recovered tabs are delivered retains unseen drafts. Panic/disconnect/
process kill preserves the last committed checkpoint. Checkpoints are periodic,
not every keystroke: changes since the last completed checkpoint can be lost.
They do not guarantee physical power-loss durability, encrypted storage, backups
or source autosave. A killed save/checkpoint may
leave a temporary file; unsupported/corrupt records are not silently erased.
