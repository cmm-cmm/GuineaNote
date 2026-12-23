#!/usr/bin/env bash
# Native Windows/ConPTY verification (Git Bash), the counterpart of
# scripts/linux/run.sh. Start Git Bash from the MSVC developer environment
# and run from the repository root with nothing else
# building or probing:  bash scripts/windows/verify.sh [OUT]   (default target/windows-out)
# Release build, then every PTY probe and the latency probes sequentially.
# The clipboard probe uses the real clipboard and restores its previous text;
# set SKIP_SYSTEM_CLIPBOARD=1 to leave the clipboard alone.
set -eu
OUT="${1:-target/windows-out}"
source scripts/verify_steps.sh
# Git Bash can put its own link.exe ahead of the MSVC tools inherited from VsDevCmd.
if [[ -n ${VCToolsInstallDir:-} && -n ${VSCMD_ARG_HOST_ARCH:-} && -n ${VSCMD_ARG_TGT_ARCH:-} ]]; then
  msvc_dir="$(cygpath -u "$VCToolsInstallDir")/bin/Host$VSCMD_ARG_HOST_ARCH/$VSCMD_ARG_TGT_ARCH"
  export PATH="$msvc_dir:$PATH"
fi
step build cargo build --workspace --release --locked
if (( step_status != 0 )); then
  finish
fi
sha256sum target/release/guinea.exe target/release/guineanote-agent.exe target/release/guineanote-mcp.exe > "$OUT/binary.sha256"
git rev-parse HEAD > "$OUT/head.txt"
git status --short > "$OUT/git-status.txt"
P=(python -X utf8)
run() {
  local name="$1"
  shift
  step "$name" "${P[@]}" "$@"
}
run unittest-observer -m unittest discover -s scripts -p test_pty_observer.py
run smoke scripts/pty_smoke.py
step build-panic cargo build -p guinea-tui --example panic_cleanup --locked
if (( step_status == 0 )); then
  run panic-cleanup scripts/pty_smoke.py --panic target/debug/examples/panic_cleanup.exe
else
  skip panic-cleanup "example build failed"
fi
run keyboard scripts/pty_keyboard.py
run dialogs-reader scripts/pty_dialogs_reader.py
run search scripts/pty_search.py --trace
run tabs scripts/pty_tabs.py
run dialog-mouse scripts/pty_dialog_mouse.py
run agent scripts/pty_agent.py
run recovery scripts/pty_recovery.py
run review-media-data scripts/pty_review_media_data.py
run review-table scripts/pty_review_table.py
run review-sql-log scripts/pty_review_sql_log.py
run find-files scripts/pty_find_files.py
run productivity scripts/pty_productivity.py
run data-formats scripts/pty_data_formats.py
run review-network scripts/pty_review_network.py
run prompt-network scripts/pty_prompt_network.py
run session scripts/pty_session.py
run restore scripts/pty_restore.py
run ai-tabs scripts/pty_ai_tabs.py
run encodings scripts/pty_encodings.py
run multi-caret scripts/pty_multi_caret.py
run auto-pair scripts/pty_auto_pair.py
run format scripts/pty_format.py
run symbols scripts/pty_symbols.py
run prompt scripts/pty_prompt.py
run large-view scripts/pty_large_view.py
run split scripts/pty_split.py
run keymap scripts/pty_keymap.py
run mark scripts/pty_mark.py
run regex scripts/pty_regex.py
run typeahead scripts/pty_typeahead.py
run line-tools scripts/pty_line_tools.py
run terminal-matrix scripts/terminal_matrix.py
run view scripts/pty_view.py --iterations 30
verify_latency "${P[@]}"
if [ -z "${SKIP_SYSTEM_CLIPBOARD:-}" ]; then
  run clipboard scripts/pty_clipboard.py --use-system-clipboard
else
  skip clipboard "SKIP_SYSTEM_CLIPBOARD"
fi
finish
