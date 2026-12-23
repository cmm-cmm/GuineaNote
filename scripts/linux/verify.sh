#!/usr/bin/env bash
# Runs inside the container (see run.sh): refresh /work/src from the host
# archive, then the local gate and every PTY probe, sequentially. Results go to
# /out. The container's Xvfb clipboard is private, so the clipboard probe never
# touches the developer's clipboard.
set -eu
OUT=/out
mkdir -p "$OUT" /work/src
cd /work/src
find . -mindepth 1 -maxdepth 1 ! -name target -exec rm -rf {} +
tar -xf /host/linux-src.tar -C /work/src
rm -rf /tmp/history
git clone -q --no-checkout /host/linux-src.bundle /tmp/history
mv /tmp/history/.git /work/src/.git
git config --global --add safe.directory /work/src
git reset -q
source scripts/verify_steps.sh
git rev-parse HEAD > "$OUT/head.txt"
git status --short > "$OUT/git-status.txt"
{ uname -a; rustc --version; nproc; head -1 /etc/os-release; } > "$OUT/platform.txt"
step fmt cargo fmt --all -- --check
step clippy cargo clippy --workspace --all-targets --locked -- -D warnings
step test cargo test --workspace --locked
step build-release cargo build --workspace --release --locked
if (( step_status != 0 )); then
  finish
fi
sha256sum target/release/guinea target/release/guineanote-agent target/release/guineanote-mcp > "$OUT/binary.sha256"
step pip python3 -m pip install --break-system-packages --target target/pty-tools psutil==7.2.2 pyte==0.8.2 Pillow
if (( step_status != 0 )); then
  finish
fi
P=(python3 -X utf8)
step unittest-observer "${P[@]}" -m unittest discover -s scripts -p test_pty_observer.py
step smoke "${P[@]}" scripts/pty_smoke.py
step build-panic-example cargo build -p guinea-tui --example panic_cleanup --locked
if (( step_status == 0 )); then
  step panic-cleanup "${P[@]}" scripts/pty_smoke.py --panic target/debug/examples/panic_cleanup
else
  skip panic-cleanup "example build failed"
fi
step keyboard "${P[@]}" scripts/pty_keyboard.py
step dialogs-reader "${P[@]}" scripts/pty_dialogs_reader.py
step search "${P[@]}" scripts/pty_search.py --trace
step tabs "${P[@]}" scripts/pty_tabs.py
step dialog-mouse "${P[@]}" scripts/pty_dialog_mouse.py
step agent "${P[@]}" scripts/pty_agent.py
step recovery "${P[@]}" scripts/pty_recovery.py
step review-media-data "${P[@]}" scripts/pty_review_media_data.py
step review-table "${P[@]}" scripts/pty_review_table.py
step review-sql-log "${P[@]}" scripts/pty_review_sql_log.py
step find-files "${P[@]}" scripts/pty_find_files.py
step productivity "${P[@]}" scripts/pty_productivity.py
step data-formats "${P[@]}" scripts/pty_data_formats.py
step session "${P[@]}" scripts/pty_session.py
step restore "${P[@]}" scripts/pty_restore.py
step ai-tabs "${P[@]}" scripts/pty_ai_tabs.py
step encodings "${P[@]}" scripts/pty_encodings.py
step multi-caret "${P[@]}" scripts/pty_multi_caret.py
step auto-pair "${P[@]}" scripts/pty_auto_pair.py
step format "${P[@]}" scripts/pty_format.py
step symbols "${P[@]}" scripts/pty_symbols.py
step prompt "${P[@]}" scripts/pty_prompt.py
step large-view "${P[@]}" scripts/pty_large_view.py
step split "${P[@]}" scripts/pty_split.py
step keymap "${P[@]}" scripts/pty_keymap.py
step mark "${P[@]}" scripts/pty_mark.py
step regex "${P[@]}" scripts/pty_regex.py
step typeahead "${P[@]}" scripts/pty_typeahead.py
step line-tools "${P[@]}" scripts/pty_line_tools.py
step terminal-matrix "${P[@]}" scripts/terminal_matrix.py
step view "${P[@]}" scripts/pty_view.py --iterations 30
verify_latency "${P[@]}"
Xvfb :99 -nolisten tcp > "$OUT/xvfb.txt" 2>&1 &
XVFB=$!
sleep 1
DISPLAY=:99 step clipboard "${P[@]}" scripts/pty_clipboard.py --use-system-clipboard
kill "$XVFB" 2>/dev/null || true
# Static musl release binaries (R0.3): build, then the smoke probe with them.
step musl-build bash scripts/release/linux-musl.sh
if (( step_status == 0 )); then
  step musl-smoke "${P[@]}" scripts/pty_smoke.py --binary target/x86_64-unknown-linux-musl/release/guinea
else
  skip musl-smoke "musl build failed"
fi
finish
