# Changelog

All notable changes. Versions follow [Semantic Versioning](https://semver.org/).
Release targets: Windows x64 and Linux x64 (static musl). macOS is not
released.

## [Unreleased]

## [0.5.0] - 2026-12-26

### Added
- **A prompt keeps its context.** Alt+Shift+X (or the `Context: …` button)
  chooses it, from the prompt or from its answer: Enter chooses and runs,
  Space only chooses. The choice is written to the prompt's `context:` line,
  one Undo step, so the button, the next send and the saved file agree; it
  used to hold for one send only.
- **Go between a prompt and its AI answer** with Alt+Shift+G or the link on
  the top border of both tabs. An answer's header says which context and
  model it came from and how long it took, also after a restart.
- **A card says what was sent** until the first word of an answer comes: the
  prompt, the context and what it does, the model and its server, the tokens.
- With the llama.cpp server, the bar shows how much of a long prompt has been
  read, in percent. While it reads on, the 180 s limit starts over.

### Changed
- **The AI loading bar glides.** It used to move by whole cells, up to seven
  at once, about 25 uneven frames a second. It is now one line whose light
  moves by fractions of a cell, 33 even frames a second, in a colour for each
  step (getting ready, thinking, answering); terminals without 24-bit colour
  get half-cell ends. Over it stand the steps done, the current one and the
  time.
- The time counts on while the model loads; it stood still until the first
  word came, as if it were stuck.
- A `context:` line that names no context there is opens the picker and says
  so. The default one used to be taken without a word.
- The Translate, Summarize and Proofread contexts expect an instruction in
  front of the text, as prompts have, and do not translate or correct it.
- The Summary prompt template names its context.
- Every quick action shows the context it uses.
- F2 finds an action by its words: a space counts as a hyphen ("save as") and
  Vietnamese works without marks ("tai lai").
- The contexts marked fast turn thinking off in Ollama too, which has a field
  of its own for it.
- With no model chosen, models that only make embeddings are passed over.
- The Agent and MCP tools ask for the secrets grant for more kinds of files
  that hold logins.
- Updated libraries with published security fixes (serde_json).

### Fixed
- **Half an answer never replaces the whole text.** An answer that was cut at
  the length limit, cancelled or broken off now says so in its header, and
  Alt+Shift+A does not put it back.
- **A prompt longer than the model's context is told.** Ollama cuts it without
  a word (to 4,096 tokens on most computers), so the answer covered only a
  part; the header now shows how many tokens the model read.
- An AI answer without a word says why instead of "done".
- Linux and macOS: a burst of more than 1 KiB of plain input (a paste without
  bracketed paste) showed only its first part until the next key.
- Saving a file that was changed or deleted outside names the keys that solve
  it.
- **Markdown views: list items keep their paragraphs apart.** The second
  paragraph of an item ran into the first ("1. **Title**Explanation"), which
  most numbered AI answers showed. Wrapped text now stays under the item's
  first word, and a list inside an item under its text.
- **Block quotes keep their paragraphs, lists and code** instead of joining
  them into one.
- Rows no longer start with a space or with the comma or full stop of the row
  before, and long headings break between words.
- The front matter of a prompt or a page shows as a small card, not as a
  paragraph between two rules.
- An AI request that fails says so in red, with what to do next, and
  Alt+Shift+R there sends it again.
- Models whose chat template takes no system message (Gemma 2 and others)
  answered with an error; the context now goes in front of the prompt for
  them.

## [0.4.4] - 2026-12-23

### Added
- **Check for a new version and update from inside.** F2 `check-update`, F9
  › About › **U** or a click on the version in the top bar shows this
  version, the latest one and how this copy was installed. **Enter** then
  closes Guinea Note, updates it and opens it again with your tabs, unsaved
  ones too. On the command line: `guinea --check-update` and
  `guinea --update`.
  - *Downloaded release:* downloads the archive from GitHub, checks the
    SHA-256 of the archive and of each file, starts the new program once and
    only then replaces the old one (and `guineanote-agent` /
    `guineanote-mcp` beside it). If any step fails, the old version stays.
  - *`npm install -g`:* npm installs the new version.
  - *`npx`, a project's `node_modules`, pnpm/Yarn/Bun, or a build from
    source:* the dialog gives the command to run, and Enter copies it.
- **A notice when a new version is out.** Once a day, two seconds after the
  start, Guinea Note asks GitHub (npm installs: the npm registry) which
  version is the latest. Nothing about you, your files or this copy is sent,
  and nothing is downloaded until you choose to update. Turn it off with F9 ›
  About › Look for new versions, or `update_check = false`.
- **Close several tabs at once.** Right-click a tab, or press Alt+Shift+W,
  for its menu: close this tab, the others, those to the left, those to the
  right, the saved ones, or all. Each row shows how many tabs it closes and
  how many of them are unsaved. The menu also opens from the tab manager
  (F12 › Close more…, or right-click a row), and each command is in F2
  (`close-others`, `close-left`, `close-right`, `close-saved`, `close-all`)
  and can have its own key.
- **Unsaved tabs are asked about before any tab closes.** The question names
  them: save them all and close, keep them open and close only the saved
  ones, close without saving, or cancel. If a save fails nothing closes. An
  AI answer still streaming counts as unsaved, a tab that changes while the
  question is open is kept, and a tab an AI Agent works in always stays.
- **View and raw text on the answer tab itself.** An AI answer has a switch
  on its top border, `View  Raw  F8`: click it or press F8 to go between the
  formatted view and the raw Markdown in the same tab, while the answer
  streams and after. F8 used to open the layout dialog there, whose review
  choice opened a second tab. A finished answer keeps your place when you
  switch.

### Changed
- **The AI answer streams into its view again, formatted, without the
  flicker.** 0.4.2 stopped the flicker by hiding the text until the answer
  was done. The causes are fixed instead:
  - The key hints flipped to "Updating review…" and back at every render,
    about eight times a second. A view now says so only when it lags behind
    for 0.4 s, or when you change its width or kind.
  - The page moved up one row for every new line, which redrew all of it.
    It now fills from the top and turns by half a page when it is full.
  - Half-arrived Markdown was drawn and then replaced (`**bold` before the
    bold text, a table's first line as a paragraph, the list of links
    moving down). Only the settled part shows now, word by word, with open
    marks closed; a table appears once its `|---|` line has arrived.
  The title and the loading bar stay over the text, in the rows the
  finished header takes, so nothing moves when the answer is complete.
  Scroll up and the view stays where you are; End follows again.
- An answer in the pane beside the tab you type in streams on too.
- Thinking that a model sends as plain text (only a closing `</think>`)
  leaves the view when its end arrives, and is kept out of the view from the
  start for that model's next answers.

### Fixed
- **Save As: a cleared name stays cleared.** Emptying the offered name (Ctrl+U
  or Backspace) while the folder list still loaded brought it back in front of
  what was typed next, so the file was saved under both names run together, or
  not at all on Windows when a full path was typed.
- **Closing one AI answer that is still arriving asks first.** The tab's own
  x, F12 and the first row of its menu stopped the answer before asking, so
  Esc left it cut short; and before the first word had arrived the tab closed
  with no question at all, also with Ctrl+W. Now the answer goes on until you
  choose to close it.
- Alt+Shift+R works in the view of an AI answer (stop it, or send its prompt
  again) as the guide says; it answered "Review is read-only".
- The F1 guide names F2 `check-update` and the K key of the close question.
- **A new AI prompt survives closing.** A blank prompt (Alt+Shift+P, nothing
  typed yet) was dropped on quitting; it now reopens as that prompt.
- **A prompt reopens as a prompt.** After the terminal window was closed, a
  crash, or when a second Guinea Note window quit last, an unsaved prompt came
  back as a plain tab: no prompt bar, no Copy prompt or Run AI, and Ctrl+S
  asked for a new name. It is a prompt tab again, on its file.
- **Closing the terminal window no longer loses the tab list.** The session
  was written only on a normal quit, so tabs opened since then were gone and
  unsaved ones lost their file, place and caret. It is now kept current while
  you work (a worker writes it, within about a second of a change).
- **What belongs to a tab comes back with it:** the values filled in for a
  prompt's variables, the Split or Review view, "Untitled N" numbers (every
  restored one was "Untitled 1") and a caret moved after the last edit.
- **AI answers come back as answers:** with their "AI · name" title, in the
  Markdown view, linked to their prompt, so sending again reuses an untouched
  answer and never overwrites an edited one. They were "Untitled 1" in plain
  text.
- Quitting before the previous session finished reopening no longer forgets
  the tabs still on their way, nor deletes their unsaved text.
- `--readonly` with unsaved tabs from before keeps them on quitting instead of
  asking to discard them.
- Two windows saving drafts at the same moment no longer show a recovery
  warning (one waits for the other), and unsaved tabs open in another window
  are not reported as missing.
- A new prompt never takes the name of an unsaved prompt that was restored.
- The empty start tab no longer stays beside recovered tabs.

## [0.4.3] - 2026-12-22

### Added
- **Put a quick action's answer back in place.** When the answer of a quick
  action (Proofread, Translate, Fix broken JSON …) is done, Alt+Shift+A in
  the answer tab (F2 `ai-apply`) replaces the text it read (the selection,
  or the whole file) with the answer, as one Undo step, and returns to that
  tab with the new text selected. A code fence the model wrapped around the
  whole answer is dropped, line breaks follow the file (LF or CRLF), and the
  text keeps the line break the original ended with. It refuses when the
  original changed after it was sent. The review's key hints and the status
  line name the key when it applies.

### Fixed
- **Sending again no longer overwrites an answer you edited or saved.** The
  same prompt or quick action sent again reused its answer tab even after
  you had changed or saved that answer, so your edits were replaced without
  a question. Only an answer left as it came is overwritten now; otherwise
  the new answer opens in a new tab.
- Shortcuts that work everywhere (Alt+Shift+R, Alt+Shift+A …) work in a
  review too: a full review used to answer every Alt+letter with "Review is
  read-only".
- Two terminal probes had drifted from the app: `pty_keyboard.py` reached
  the language row with End (it is the second row since Settings grew) and
  `pty_responsiveness.py` expected a tab switch to wrap around (off by
  default) and an error badge text that is shortened on a narrow pane.

## [0.4.2] - 2026-12-22

### Changed
- **The AI answer no longer flickers while it streams.** The Markdown view
  of the answer tab re-rendered the growing text every 200 ms, so the page,
  its header and its outline flashed the whole time. While the model works
  the view now shows only a title that says what it is doing (starting,
  thinking, answering) and a loading bar that runs back and forth; the
  whole answer renders once, when it is done. Shift+F8 still shows the raw
  text as it arrives.

### Fixed
- **Ctrl+C copies the AI answer from its view.** In a Markdown or text
  review Ctrl+C did nothing, so a finished answer read in its view could
  not be copied. It now copies the whole source text (the answer as
  Markdown); the data grid keeps copying its cell.
- **Shift+F8 Close stays in the key hints on a narrow pane.** The new
  "Ctrl+C Copy all" hint comes last and shows only when it fits, so at 80
  columns the review keys are no longer cut off.

### Performance
- A streaming answer is no longer parsed and laid out again and again (the
  whole answer every 200 ms, so the cost grew with its length); it is
  rendered once at the end.
- While only a local AI job runs, the event loop wakes every 20 ms instead
  of every 8 ms, and an answer streaming in another tab no longer redraws
  the tab you are working in.
- The streaming answer keeps one Undo step instead of up to 2,048 small
  ones (the finished answer is still one clean, undoable draft).

## [0.4.1] - 2026-12-22

### Fixed
- **The AI answer streams in the Markdown view again.** In 0.4.0 the answer
  tab opened as a Markdown preview that showed nothing until the model
  finished: the preview waited for a 40 ms pause that a streaming answer
  never makes, and threw away each render that the next words had already
  made stale. It now renders at least every 200 ms while text keeps
  changing, shows a render of slightly older text until the newer one is
  ready, and keeps the last line in view while the answer grows, unless you
  scroll up.
- A Markdown or text review no longer jumps back to the top when it renders
  again (a window resize, a theme change).

## [0.4.0] - 2026-12-22

### Added
- **Contexts for the local AI.** Every request now carries a short system
  prompt for its job: Default, Translate (Vietnamese to English, anything
  else to Vietnamese), Write a prompt, Summarize, Proofread, Explain and
  Data / JSON. Jobs that need no reasoning (translate, summarize, proofread,
  data) ask the model to skip its thinking
  (`chat_template_kwargs.enable_thinking = false`, honored by the llama.cpp
  server and vLLM, ignored elsewhere; a server that refuses the field gets
  the request again without it), which is most of the wait with reasoning
  models. A prompt picks its context with `context: translate` in its front
  matter; otherwise F9 › Local AI › Default context is used. F2
  `ai-run-with` picks one for a single send.
- Your own contexts in `ai-contexts.toml` beside the preferences file (F9 ›
  Local AI › **E**, F2 `edit-ai-contexts`, commented template the first
  time); saving applies it at once. The same id replaces a built-in one.
- The quick actions on a selection add Proofread, Turn into a prompt and
  Explain (nine rows, 1–9 picks), each sent with its context.
- The prompt bar shows a coloured **Run AI Alt+Shift+R** button beside Copy
  prompt (red Stop AI while answering) and a **Context: …** button that
  opens the context picker. The picker lists every context with a short
  line on what it is for, marks the one in use and the fast ones (no
  thinking), and sends the prompt with the one you pick. Your own contexts
  can carry `description` / `description_vi` for that line.
- **Save As browses folders** like Open: choose a folder, type the file name
  (it starts with the current one), Enter saves. Save of an untitled tab and
  Save in the unsaved-changes dialog use it too. A whole path typed as the
  name still works, and F2 `save-as-path` keeps the old typed-path dialog.
- F2 `ai-thinking` opens the kept thinking of an answer in its own tab.
- **Smarter Open and Save dialogs.** The folder shows as a path you can
  read (`dự án › ghi-chú`, the current folder bold); every entry shows its
  kind, size and when it last changed (wide windows), and the line under
  the list describes the chosen entry or counts folders and files. Typing
  filters as you go and ranks names that start with the text first, then
  words inside names, then any part, then the letters in order, with the
  matched part highlighted; Vietnamese marks are optional (`ghi chu` finds
  `ghi-chú.md`). When saving, Ctrl+R lists the folders of recent files, a
  name that is already taken in that folder is pointed out in red before
  you press Enter, and the tab's own file gets a plain hint instead.
- **Read and write failures stand out:** a red `!` and a red, bold message
  on the status bar that names the file and what failed ("Cannot save
  main.rs: …"), with the usual system reasons (permission denied, no such
  folder, disk full, file in use) in Vietnamese.

### Changed
- **The model's thinking is never written into the answer tab.** Besides
  `reasoning_content` and `<think>…</think>`, Guinea Note now recognises
  thinking whose opening tag the model's chat template already wrote (only
  `</think>` arrives, as with Qwen and Gemma models): text shown as the
  answer is taken out again when that tag arrives, and text that starts
  with a heading such as "Thinking Process:" is held back as thinking. The
  status line says "the model is thinking (hidden)" with its size, and the
  finish message says how much was left out. F9 › Model thinking is now
  Hide / Keep to view (`show_thinking` keeps it for F2 `ai-thinking`).
- **AI answer tabs open in the Markdown review**, so headings, lists and
  tables read as formatted text; F8 shows the source, and sending again
  keeps the view you chose. Blank lines left before the answer are trimmed.

## [0.3.1] — 2026-12-22

### Changed
- **Local AI on your local network.** The AI server may now run on another
  computer on your network, for example a laptop calling the desktop with
  the GPU: F9 › Local AI › Server › **A**, then `http://192.168.1.20:11434`.
  Accepted hosts are this computer (127.0.0.1, ::1, localhost), private
  IPv4 ranges (192.168.x.x, 10.x.x.x, 172.16–31.x.x, 169.254.x.x),
  100.64–127.x.x as used by Tailscale and similar VPNs, IPv6 `fc00::/7`, and
  local names (`desktop`, `pc.local`, `ai.lan`, `nas.home.arpa`,
  `box.internal`). A name is looked up only when a request starts, and
  every address it gives must be local. Public addresses, internet domain
  names, `0.0.0.0` and `https://` are still refused before anything is
  sent, so nothing goes to the internet and no API key exists.
- The F9 probe checks the chosen server too when it is on another computer
  or port (it waits up to 1.5 s for it); the network is never scanned. A
  LAN server that does not answer (the laptop is away from home) is kept
  instead of being replaced by a server on this computer, and the note says
  which servers this computer has.
- F9 › Local AI says when prompts go over the network as plain http (not
  encrypted), so they are sent only on a network you trust.
- Clearer messages: an address outside the local network, `0.0.0.0` (the
  address a server listens on), and an unreachable server on another
  computer (is it shared on the network?).
- `docs/LOCAL_AI.md` explains how to share LM Studio (Serve on Local
  Network), Ollama (`OLLAMA_HOST=0.0.0.0`) and llama.cpp (`--host 0.0.0.0`)
  on the network, and WSL in NAT mode can now reach Ollama on Windows.

## [0.3.0] — 2026-12-21

### Added
- **Local AI.** Alt+Shift+R (F2 `ai-run`) sends the finished prompt tab to
  an AI server running on this computer (LM Studio, Ollama, the llama.cpp
  server or any OpenAI-compatible one) and streams the answer into a new
  tab. On any other tab it offers quick actions on the selection (or the
  whole file up to 256 KiB): summarize, key points, translate to Vietnamese
  or English, fix broken JSON, or your own instruction. The answer tab is
  read-only while it streams and then an ordinary unsaved draft; Esc,
  Alt+Shift+R again or closing the tab stops the server. Sending the same
  prompt again reuses its tab. Reasoning models' thinking is left out, or
  quoted above the answer if turned on. Off by default.
- Only `http://` to `127.0.0.1`, `::1` or `localhost` is ever called: other
  hosts and `https://` are refused without a DNS lookup, proxy variables
  are ignored and redirects are not followed. No API keys, no bundled
  models, no new third-party crates (a small HTTP/1.1 client in the new
  `guinea-llm` crate).

### Changed
- **Settings (F9) is redesigned** with every option in six sections:
  Appearance, Editor, Files & session, Local AI, MCP apps and About (where
  the settings files are). New rows: syntax colors, mouse, tab width, draft
  recovery, session, large file warning and clipboard. Options that apply
  only when Guinea Note opens again say so, and options the `--config` file
  sets are marked. Tab / 1–6 move between sections. Local AI finds servers
  on 127.0.0.1, lists their models, sends a test (T) and takes a typed
  address (A); the choice is saved in `ai.toml`.

## [0.2.4] — 2026-12-21

### Changed
- Unsaved tabs brought back after a crash keep their own name (the file's
  name, or Untitled N) without the "Recovered ·" / "Khôi phục ·" prefix on
  the tab. The status line still says the drafts were reopened, and Save As
  still keeps them; tabs restored by hot exit were already shown without it.

## [0.2.3] — 2026-12-21

### Security
- Prompt includes never open network paths on Windows. A
  `{{file:\\host\share\…}}` include (also `//host/share`, `\\?\UNC\…`)
  made Windows connect to that host over SMB and send the user's NTLM
  credentials as soon as the path was resolved: from Copy prompt in the
  editor, or from an AI client calling `prompts/get` / `get_prompt` on
  `guinea --mcp` for a prompt in a cloned repository. Each such include
  also froze the editor (or the MCP reply) for about 20 s. Network and
  device paths, and links to them, are now refused before any file access,
  unless the prompt itself is on that share. Verified on Windows:
  `scripts/pty_prompt_network.py` saw SMB connections to all three test
  hosts before and none after.
- Prompt includes skip more login files (`.git-credentials`, `.pgpass`,
  `_netrc`, `.pfx` / `.p12` certificates, every file in `.ssh`, `.aws`,
  `.kube`, `.docker`, `.gnupg`), and Copy prompt no longer allows the
  working folder for a saved prompt (started from the home folder, it let
  a prompt pull in `~/.kube/config`).

### Changed

- The welcome tab is redesigned: the Guinea Note logo (a terminal icon and
  the "GuineaNote" wordmark in pixel letters, in the brand colours; 256-
  and 16-colour terminals get matching colours, NO_COLOR shows the name in
  plain letters), the version and four start buttons (New AI prompt, Open a
  file, New document, Recent files), and a Highlights list of the main
  features with their keys from your keymap. Short or narrow screens drop
  the highlights, then the icon.
- New prompts start blank. Alt+Shift+P (also the **+ Prompt** button in the
  tab bar and on the welcome tab) asks first: a blank page or one of the
  built-in templates (Structured, Code review, Summary, Rewrite or
  translate), plus your own `*.prompt.md` files in `templates/` inside the
  prompt library. Alt+Shift+T inserts a template's sections into the
  prompt tab you are writing. A blank prompt opened on an empty start
  replaces the welcome tab.

### Added
- Settings (F9) has an **AI · MCP** section, and **M** (or F2 `mcp-setup`)
  shows how to connect AI apps: the server command (the full path when
  `guinea` is not the one on PATH), the prompt library and how many prompts
  it holds, and the line or config for Claude Code, Codex, Antigravity CLI,
  opencode or any app that reads `mcpServers` JSON; Enter copies it. On
  Windows the line names the real `guinea.exe` when the npm install put only
  `guinea.cmd` on PATH, which Claude Code, Codex and other apps that start
  programs directly cannot run ("file not found").

### Fixed
- The editor's prompt library follows `GUINEANOTE_PROMPTS` like
  `guinea --mcp`: New prompt saved elsewhere, where AI clients did not
  see it.
- Prompt names are usable everywhere: a file `tóm tắt.prompt.md` (or
  `name: Tóm tắt`) is listed as `tóm-tắt` instead of a name with spaces,
  which is not a valid resource URI or slash command; resource URIs are
  percent-encoded, and the old spelling still finds the prompt.
- Windows: `Ctrl+\` splits the editor (the Windows input reader dropped
  the key, so it did nothing); `Ctrl+]` reaches user keybindings.
- Windows: a saved `keybindings.toml` or `theme.toml` applies at once (the
  saved path `\\?\C:\…` did not match the settings path, so nothing
  happened until the next start).
- Windows: an unsaved tab kept by hot exit saves to its file again instead
  of being refused with "destination already exists".
- Formatting SQL in a CRLF file no longer doubles the line break after a
  `--` comment (it was saved as `\r\r\n`, a blank line on reopen).
- Small screens: a data grid in a short pane shows its rows (at 40×12 it
  showed only its title and key hints; at 30×9 the column names and rows
  now fit), and the prompt variables dialog keeps the value field in view
  at 30×9.
- A status message about one tab ("Reviewing as a table…") no longer
  stays on screen after switching to another tab, and an empty message
  line no longer shows a lone "●".
- Prompt tabs: Copy prompt, Variables and Insert tab work only in a
  `*.prompt.md` tab (elsewhere Copy prompt read `{{…}}` in templates as
  variables and copied the file); after a copy, the first include left out
  is named with its reason (translated in Vietnamese); Insert tab refuses a
  tab over 4 MiB and fences data-grid rows with a fence longer than any
  backticks in the cells; Backspace in a variable removes a whole
  character; the bar reads "+1 included file" (the estimate counts the
  prompt's own text).
- Prompt files are shown as "Prompt" (Open file, tab list, F10, frame and
  status bar), not "Markdown"; F10's header names the real encoding
  instead of always "UTF-8", and paths wrap between folder names.
- Save As starts from the current path; Ctrl+W in a dialog's input removes
  the last path part (or word).
- F1 help no longer leaves one word ("F9") alone on a row.
- Review: formatted TOML keeps the file's order of tables and keys (it was
  sorted, so `[package]` came last); ENV/INI fields and review headings wrap
  between words and after `/` instead of mid-word; Alt+M on a review too
  narrow for the contents panel says so instead of toggling it unseen.
- Settings (F9) shows whole theme choices with ‹ › for the rest instead of
  a cut "Cu…" chip at 80 columns; the chosen one always shows.
- A comparison tab's status reads "Comparison" instead of "New buffer";
  the grid's header rule ends with "┤" after the last column.

## [0.2.2] — 2026-12-20

### Fixed
- A confirmation button's key and label ("Esc  Hủy") no longer touch the
  button's right edge on a narrow screen.
- The word completion list stays beside the text: it no longer covers the
  line numbers, and a blank column separates it from the text behind.
- Find results use the dialog's width (wide screens showed only about 30
  characters after the match); narrow screens keep the match in view and
  mark cut text with "…".
- Find options drop their Alt keys before an option name is cut.
- Input dialogs are named for what they do (Lọc dòng, Chạy lệnh, Đi tới
  dòng, Tìm trong file, Lưu thành…) instead of "Mở / Tìm / Lưu", are
  shorter, and cut their hint with "…".
- Dialog titles drop a trailing "· key" part whole instead of showing half
  a key name.
- Vietnamese screens: review tabs read "Xem · …", the review options dialog
  "CHẾ ĐỘ XEM", and the large-file find prompt is translated.
- The data grid of a .csv/.tsv file opened with "Xem dạng bảng" stays CSV /
  TSV, and separators are named in words ("dấu tách ;") instead of a bare
  symbol or English word.

### Performance
- The formatted JSON view no longer builds a value tree: the text is
  checked and re-indented in one pass (4 MiB: about 125 ms → 51 ms) with the
  same output as before.
- SQL review allocates less per statement (4 MiB: about 90 ms → 77 ms).

### Tests
- The layout audit covers 47 screens (16 new: large-file view and find,
  word completion, quit with several unsaved tabs, row filter, send rows,
  insert into prompt, go to section, encoding, word wrap, status errors…)
  and waits for search results before checking.

## [0.2.1] — 2026-12-20

### Fixed
- Dialogs no longer run into the screen behind them: the screen is faded,
  a blank cell surrounds every dialog's frame, and thin strips of borders
  and words beside a large dialog are cleared (Settings keeps the screen in
  colour, since it previews the theme there).
- Editor text keeps a blank column before the right border and scrollbar.
- A long status message ends in "…" two cells before the F1/F2 hints; the
  save state and file format drop whole on a narrow status bar instead of
  being cut mid-word.
- Confirmation buttons size to their labels ("Không lưu" no longer shows as
  "Không l…" at 44 columns), and clipped labels keep a blank inside the
  button.
- Tab manager names, the AI prompt bar, review headers ("TRỰC TIẾP · CHỈ
  ĐỌC" is now translated), the F10 summary and one-row dialog text drop or
  clip whole words with "…" instead of touching the next label.
- The Markdown/JSON outline panel no longer touches the review's frame.
- Help wraps between words.

### Performance
- Typing in a long AI prompt tab no longer recounts the whole prompt on the
  keystroke: prompts over 64 KiB are counted on a worker (3.5 ms → 0.35 ms
  per key at 512 KiB).

## [0.2.0] — 2026-12-19

Guinea Note is for reading content and raw data and for writing AI prompts,
not for programming: language servers are gone again and Ctrl+R lists
headings and sections only.

### Added
- AI prompt tabs: any `*.prompt.md` file (Markdown with an optional front
  matter) opens as a prompt tab with a bar showing its `{{variables}}` (and
  how many are empty), a token estimate, included files and its length, plus
  Copy prompt and Variables buttons. Alt+Shift+C (F2 `copy-prompt`) copies
  the finished prompt: empty variables are asked for first, defaults fill
  the rest, and `{{file:path}}` includes a text file from the prompt's
  folder (secrets such as `.env` are never included). The copy goes to the
  system clipboard, or through the terminal (OSC 52) over SSH or when the
  system clipboard fails. Alt+Shift+V fills in the variables (kept for the
  tab), Alt+Shift+I inserts another tab's selection or text in a labelled
  fence, and F2 `new-prompt` creates a prompt from a template in the prompt
  library (`prompts/` beside the preferences). `{{…}}` tags are highlighted
  in Markdown.
- `guinea --mcp`: a read-only MCP server on stdio that gives AI apps the
  prompts of the prompt library and the current folder (or `--root DIR`) as
  MCP prompts with their variables as arguments, as `guinea-prompt://NAME`
  resources, and as the `list_prompts` / `get_prompt` tools for clients
  that only call tools. Checked with the MCP Inspector, opencode and Gemini
  CLI; setup for Claude Code, Claude Desktop, Codex, opencode, Antigravity,
  Gemini CLI, Cursor and VS Code is in `docs/PROMPTS.md`.
- Data grid to prompt: `p` in a data grid sends the rows shown (filtered and
  sorted, up to 5,000) to a prompt tab, a new prompt or the clipboard as a
  Markdown table, CSV or JSON, with a line naming the source, the row and
  column counts and the filter.
- Very large files open read-only without loading: the large-file question
  now offers V View read-only (focused) beside Open anyway. Only the lines on
  screen are read from disk while a line index builds in the background, so
  a 2 GB log opens at once and stays near 10 MB of memory. Ctrl+F searches
  the whole file on a background thread (Esc stops), Ctrl+G goes to a line,
  Shift+arrows select lines and Ctrl+C copies them.
- Hot exit (like Notepad++ and VS Code): quitting with unsaved tabs no longer
  asks to save. Each unsaved tab is kept as a private draft and the next
  launch reopens every tab in its place with its text, still on its file;
  the file on disk changes only on Ctrl+S, which still refuses to overwrite a
  file changed elsewhere meanwhile. Kept tabs also come back when files are
  named on the command line. F9 Settings › Keep unsaved tabs (on by default,
  `hot_exit` in config) turns it off; when a draft cannot be written the
  usual question appears instead.
- Files that are not UTF-8 open and edit: UTF-16 LE/BE with a BOM (as Excel
  and Windows tools export) and, for anything that is not valid UTF-8,
  Windows-1252. Ctrl+S writes them back in the same encoding, byte for byte
  when unchanged. F2 Encoding (or a click on the encoding in the status bar)
  reopens a file as Windows-1258 (Vietnamese), 1250, 1251, Shift_JIS,
  GB18030, Big5 or EUC-KR, or saves it as UTF-8, UTF-8 BOM, UTF-16 or one of
  them. Decoding and encoding are strict: bad bytes refuse the file, and a
  character the encoding cannot hold asks to save as UTF-8 instead.
- Several carets and block selection. Alt+Shift+arrows select a block
  (Notepad++ column mode, in display cells: a wide character at an edge is
  taken whole, short lines get a caret at their end); Alt+drag does the same
  with the mouse and Alt+click adds or removes a caret. Alt+N selects the
  next occurrence too, Alt+Shift+N every occurrence, Ctrl+Alt+Up/Down add a
  caret above or below. Typing, Backspace, Delete, Enter, Tab and paste act
  at every caret (a paste of as many lines as carets puts one line at each),
  arrows, Home, End and word moves move them all, Copy joins the selections,
  and a run of keystrokes undoes in one step. Esc goes back to one caret.
- Brackets and quotes close themselves: typing `(`, `[` or `{` adds the
  closer, a typed closer steps over the one already there, a selection is
  wrapped, and Backspace in an empty pair removes both halves. In code and
  data files `"`, `'` and a backtick pair too (not in plain text, Markdown or
  logs, where they are apostrophes); nothing pairs in front of a word.
  F9 Settings › Auto-close brackets (on by default, `auto_pair` in config)
  turns it off.
- Format JSON and SQL in place: Alt+Shift+F (F2 `format-document`) formats
  the selection, or the whole file without one. JSON (also with comments and
  JSON5) gets one value per line, indented like the file (spaces when it has
  no indentation yet), with `{}` and `[]` kept short; F2 `minify-json` puts
  it on one line. SQL is laid out clause by clause with every `VALUES` row
  and every comment. Only whitespace changes: strings, numbers, duplicate
  keys and comments come out byte for byte (the result is checked), a
  syntax error is named by line and column and changes nothing, and one
  Ctrl+Z undoes it. Large files are formatted in the background (15 MiB of
  JSON in about 0.4 s).
- Go to section (Ctrl+R): the headings of a Markdown file, the sections of
  TOML/INI/config files, YAML top-level keys and SQL tables, views and
  indexes, in a list nested by level. Typing filters (names containing the
  text first, then names with its letters in order), Enter selects the name
  in the editor, and F2 `next-section` / `prev-section` step between them.
  120,000 headings list in about 30 ms. Programming languages get no
  outline: Guinea Note is for reading content and data, not for code.
- Split editor: Ctrl+\ (F2 `split-editor`) shows the active tab and the tab
  used before it side by side; Ctrl+\ again closes the split. Keys go to
  the focused side (highlighted frame, caret); Alt+W or a click moves to
  the other side, the wheel scrolls either. Each side keeps its own caret,
  scroll and file, and choosing the other side's tab in the tab bar, F6/F7
  or Ctrl+P moves the focus there. Typing with two 2 MiB files on screen is
  as fast as with one.
- Your own keys: F2 `edit-keybindings` opens `keybindings.toml` beside the
  preferences, a commented list of every action with its default keys.
  Write `"action" = "Alt+O"` (or a list, or `""` for none) and save: the
  keys apply at once, win over a default that used them, and show in F2,
  hints and buttons. Unknown actions and keys that would stop typing are
  skipped and named; a file that is not valid TOML changes nothing.
- Your own colours: F2 `edit-theme` opens `theme.toml` with every colour of
  the current theme (`base` plus `"#rrggbb"` values). Saving it switches to
  the new Custom theme, which F9 Settings also offers and which 256-colour
  terminals get as their nearest colours.

## [0.1.11] — 2026-12-19

### Added
- Markdown Review names GitHub alerts in the interface language and gives
  each kind its own color.
- Smarter Enter: Markdown and plain-text lists continue with the next
  bullet, number or unchecked task box and end on an empty item; in code a
  line ending with `{`, `(` or `[` (`:` in Python and YAML) indents one more
  level and Enter between a bracket pair puts the closer on its own line.
  Pasted text is never changed.
- Review navigation: `]` / `[` (or `n` / `p`) jump to the next or previous
  heading, `d` / `u` scroll half a page, `g` / `G` go to the start or end and
  Shift+Space pages back. The mouse wheel over the outline moves its
  selection without jumping.
- Faster wheel scrolling: 3 rows a notch, rising to 6 and 9 while the wheel
  keeps turning quickly; Alt+wheel scrolls a page.
- SQL review: statements by kind, tables read and written, checks for risky
  statements, a card per `CREATE TABLE` with keys, defaults, references and
  indexes, relations between tables, each statement laid out clause by
  clause, and `v` for the rows of `INSERT … VALUES` in the data grid.
- Log review (`.log`): lines per level with bars, the first and last
  timestamp, errors and warnings in a list and in the outline, and every line
  coloured by level, stack traces included.
- Alt+J goes to the matching bracket (again to come back); Alt+Shift+J
  selects to it, both brackets included.
- Faster tab switching: Alt+1 … Alt+8 go to that tab and Alt+9 to the last;
  the tab manager (Ctrl+P / F12) opens on the tab used before, so Ctrl+P,
  Enter goes back to it.
- Wrap-around tab switching is an F9 Settings option (`tab_wrap`), off by
  default: F7 on the last tab and F6 on the first now stay put and say so.
- Tab compare: Ctrl+D (or the Compare button) in the tab manager compares
  the chosen tab with the active one, and `r` in the compare tab compares
  the same two tabs again after edits (`n` / `p` say when it is out of date).

### Changed
- The main menu appears above tab management. F9 opens Settings and F10
  opens File Details.
- F9 Settings redesigned in three groups (Appearance with a live palette
  preview, Editor, Language), with a help line for the focused row, 1–4 to
  jump, D for the defaults and Apply / Defaults / Cancel buttons. The change
  margin is now a Settings option, remembered in `view.toml`.
- Dialogs share one look: the title is a filled tab, wide dialogs show the
  `Esc` key on the frame, every button shows its key as a cap (`Enter`,
  `Esc`, `S`, `D`, `Y`), the primary action comes first, and the Keyboard
  guide draws section titles as headings and key names as keys.
- Markdown Review renders about 7% faster (word counting skips letter and
  digit runs).
- Markdown Review lays out embedded HTML instead of printing its tags
  (`<p align="center">`, `<br>`, `<details>`, `<kbd>`, entities…), and remote
  badges become one-line chips instead of a card each.
- Structured reviews offer `v` only when the file has another view.

- Mermaid `fa:fa-…` icon tokens are dropped from labels, so diagrams use
  only characters of the terminal's default font.

## [0.1.10] — 2026-12-16

### Added
- Split view close controls and synced scrolling: close Split/Review directly with
  `Shift+F8` or `Alt+F8`, the clickable `× Close Shift+F8` chip on the Split
  review border, or `F8 → 3 Close view`. Scrolling the source editor keeps the
  Split review pane (Markdown, structured data, and CSV/TSV Data Grid) in sync
  while preserving manual wheel scrolling over the review pane.
- Markdown review diagrams and embedded images: Mermaid `xychart-beta`, `gantt`,
  `mindmap`, `timeline`, generic `chart`/`bar`/`sparkline` blocks, offline
  `data:image/...;base64,...` and `data:image/svg+xml` previews with remote/UNC
  guards, plus upgraded SVG rasterization (`<polygon>`, `<polyline>`, `<title>`,
  `rgb()`).
- Visual structured data review upgrades: YAML Tree view and outline (cycling
  Formatted → Tree → Interactive Grid via `v`), true last-child connectors and
  entity references in XML Tree, rounded summary cards, semantically colored
  record cards, and visual mode pills in the full review header.

### Changed
- Smart highlighting paints other visible occurrences of any single-line
  non-blank selection with a distinct background fill across all four themes
  (Navy, Graphite, Light, High contrast) instead of underlining, and reports
  visible match counts (`SEL n · m×`) in the status bar.
- Top header and tab bar layout: tab management controls (`Tabs n/m`, `+ New`,
  `Save`, `Close`, `<`, `>`, `All F12`) moved up into the top header row so the
  tab strip uses 100% of the row width for open tabs, 1-cell Consolas-safe menu
  icons were added to the menu and command palette, Split view content now
  starts on the exact same row on both panes with a 1-cell gap between frames,
  and the duplicated bottom shortcut menu row was removed to give more vertical
  editing space.

### Fixed
- Removed the redundant `Cargo.toml` `homepage` Cargo warning by pointing it at
  `https://guineanote.konexforge.com/`.

## [0.1.9] — 2026-12-13

### Added
- npm on Linux x64: `npx guinea-note` and `npm install -g guinea-note`
  install `@cmm_cmm/guinea-note-linux-x64`, the static musl binary of the
  release archive.

### Fixed
- The Linux npm package carries `bin/guinea` as executable (mode 0755).
  Before, the launcher had to chmod it at first run, which fails when root
  installed the package globally and another user runs `guinea` (`EACCES`).
  Staging npm packages on Windows now gives the same tarballs as the
  release workflow (LF text files, executable launcher script).

### Removed
- winget is no longer a release channel: the release workflow no longer
  prepares or submits winget manifests, and the README and website no
  longer mention a winget package. Install with npm, the GitHub Release
  archives or Cargo.

## [0.1.8] — 2026-12-13

### Added
- Color themes in F10 Settings: Navy (the default), Graphite, Light and
  High contrast. Choosing one previews it at once; Enter keeps it, Esc goes
  back. The choice is remembered in `view.toml`, and `theme = "..."` in a
  `--config` file takes precedence. 256-color terminals get the nearest
  palette colors; ANSI 16-color mode and `NO_COLOR` are unchanged.
- Home goes to the first non-blank character of the line, and a second
  press to the line start, as in Notepad++ and VS Code. Shift+Home selects
  the same way.
- Double-clicking text selects the word under the pointer (Vietnamese words
  with diacritics included); a triple-click selects the whole line.
- Esc in the editor clears a selection and leaves the caret where it was.
- Ctrl+/ toggles a line comment (the `toggle-comment` command), also on
  terminals that send it as Ctrl+7 and in the Windows console.

### Changed
- Less flicker while scrolling, typing and opening dialogs: each frame now
  reaches the terminal as one write (PageDown used to take about 11 writes
  per frame) and is marked as a synchronized update where the terminal
  supports it, so a half-drawn screen is never shown. Legacy Windows
  consoles get the single write without the marks.
- The large-file prompt no longer leaves "Opening… typing is queued" on the
  message line while it waits for Y or Esc.
- CSV, TSV and other delimited files open in Review about twice as fast: a
  4 MiB CSV in about 17 ms instead of 31 ms. Column statistics read each
  cell once, and files without quote characters are split in place.
- Review renders source and data with fewer allocations: a 4 MiB JSON file
  takes about a fifth fewer instructions and a 4 MiB Markdown file about a
  third fewer (word counts for Latin and Vietnamese text no longer go
  through the Unicode word tables).
- Opening a large file counts its line endings in vectorised passes: an
  8 MiB file is read into a document with 13–20% fewer instructions.
- Typing on a very long line is faster: on a 1 MiB single line, a key plus
  its frame takes about 0.55 ms instead of 2.1 ms (no wrap) and 1.9 ms
  instead of 4.4 ms (wrap). Small and normal files were already below 1 ms
  and stay there.
- Line numbers keep one blank column before them, so two-digit and longer
  numbers no longer touch the editor border.
- The tab manager (Ctrl+P / F12) is as tall as the open tabs need, up to
  13 rows, instead of filling the screen.
- Wrapped rows of very long lines and plain-ASCII code draw with less work:
  about a third fewer instructions per frame on a 1 MiB wrapped line and 14%
  fewer on a 10 MiB source file.
- Command list (F2): descriptions start in one column even when a command
  name is long, and a long description is shortened instead of hiding the
  command's key.
- Drawing the editor takes about a third fewer instructions per frame for
  plain, Latin and Vietnamese text.
- Review opens faster: a 4 MiB Markdown file in about 100 ms instead of
  160 ms, a 4 MiB JSON file in 150 ms instead of 170 ms.
- Ignore-case search is about a quarter faster on large files, and comparing
  two identical large tabs takes half the time.
- Find/Replace: when nothing matches and Match case is on, the status says so
  and names Alt+C.

## [0.1.7] — 2026-12-12

### Added
- Key/value colors for raw data formats in the editor and the review. TOML,
  YAML, XML/HTML, INI, Config, Properties and ENV now have their own
  lexers. Keys get a separate color (sky blue; light cyan in 16-color
  terminals). Values are colored by type: strings green; numbers, dates and
  booleans amber. Section and table headers, anchors, tags, references,
  entities and comments are marked too. Multi-line constructs keep their
  colors across lines: YAML block scalars, TOML `"""` strings, XML tags and
  attribute values that continue, CDATA, and properties continuation lines.
- New SQL and Dockerfile lexers. SQL: keywords, types, functions, quoted
  identifiers, parameters and `/* */` comments across lines. Dockerfile:
  instructions, flags, `KEY=value`, references and `RUN … \`
  continuations.
- Config files: nginx-style `;` / `{}`, Apache `<Section>` tags, and a
  `.config` starting with `<` (XML) or `{` (JSON5). Docker Compose:
  `${VAR:-default}` interpolation and `- NAME=value` environment items.
- The review's JSON tree, XML structure/tree and INI/ENV/Properties field
  lists use the same key and value colors.
- Parse errors in review show the message and its line and column. Below them
  are the source lines around the error, colored, with the failing line
  marked and a caret under the column (JSON, JSON Lines, JSON5, TOML, YAML,
  XML including attribute errors, INI). Previously only one red line was
  shown.
- More data files are detected. XML: XAML, MSBuild projects, resx, nuspec,
  plist, KML, GPX, RSS/Atom, WSDL, XLIFF, XHTML. JSON: GeoJSON, TopoJSON,
  web manifests, HAR, JSON-LD. TOML: `Cargo.lock`, `poetry.lock`, `uv.lock`,
  `pdm.lock`, `Pipfile`. YAML: `.clang-format`, `.clang-tidy`, `.yamllint`,
  `CITATION.cff`. INI: `.inf`, `.cnf`, `.desktop` and systemd units. Config:
  `.gitmodules`, `.flake8`, `.pylintrc`, `.coveragerc`, `.pypirc`. A
  leading `<?xml` or `%YAML` selects XML or YAML for generic and
  extensionless files.

### Changed
- JSON `true`, `false` and `null` are colored as values (amber) instead of
  keywords.
- The background scan of multi-line syntax state now also stops after 6 ms
  per frame. Ctrl+End in a 240,000-line file took 29–43 ms; it now takes
  about 11 ms. Colors near the end of the file appear a few frames later.

## [0.1.6] — 2026-12-12

### Changed
- CSV/TSV review no longer re-renders the whole table for each column step,
  and no longer stops at the first row with a different field count. The
  old fixed table and `←→` column paging are replaced by the data grid.
- Unsaved-changes dialogs offer Save first, as Notepad++ does. Closing a
  tab offers Save (focused; Save as… for an untitled tab, which then closes),
  Don't save and Cancel. Quitting offers Save all & quit, Discard & quit and
  Cancel. Each button shows its key (S, D/Y, Esc). Dialogs are sized to
  their text, and text no longer runs under the buttons in small windows.
- Opening and saving large files is faster where SHA-256 runs in software
  (CPUs without SHA extensions): opening hashes beside building the document,
  and saving checks the original and hashes the new bytes while writing.
  10 MiB: open about 29 % and save about 24 % faster; the same checks run.
- The open/save conflict fingerprint uses XXH3-128 instead of SHA-256, and
  files up to 128 MiB are read whole and built on several threads. Opening
  10 MiB again on Windows: 42–76 → about 15 ms. The same conflict checks run.
- F9 file details show the SHA-256 of the file on disk (computed when F9
  opens) and whether it still matches the last open/save, instead of the
  SHA-256 recorded at the last open/save.
- Crash recovery checkpoints large drafts less often: every second up to
  1 MiB of changed drafts, then up to every 30 s at 64 MiB. Typing in a
  40 MiB file wrote 2,400 MiB a minute of drafts; it now writes about 80.
  Recovery drafts keep their format; 0.1.5 can still read them.

### Removed
- Page Map, including its Settings option and Alt+P shortcut. Older config
  files with `page_map` still load.

### Added
- Change history margin (Notepad++ Change History). Lines that differ from the
  file on disk are marked with an amber `▌` in the line-number margin, and
  lines changed since opening that are already saved with a green `┃`. Marks
  follow edits, Undo/Redo, saves and background saves; Undo back to the opened
  or saved text clears them, and Replace All or worker tools mark only the
  lines that changed. F2 `change-next` / `change-prev` jump between changes.
  `change_history = false` turns it off. Memory and comparison work are
  bounded: a large file replaced as a whole is marked as all changed.
- Find in Files (Ctrl+F3, also Ctrl+Shift+F where the terminal sends it; F2
  `find-in-files`): search a folder with Match case / Whole word / Regex and
  file filters (`*.rs *.md`, `!target` excludes). Results open in one
  read-only tab grouped by file; Enter opens the result at its match, and F2
  `result-next` / `result-prev` step through them. Open tabs are searched as
  edited. Hidden entries, links, binary, non-UTF-8, over-16 MiB and credential
  files are skipped and counted; network folders are refused. The search runs
  on a worker, Esc cancels it with partial results, and it stops at 10,000
  lines or 50,000 files.
- Word completion (Ctrl+Space; F2 `complete-word`): a popup beside the caret
  lists words from all open tabs that start with the word before the caret,
  most frequent in the active tab first. Typing narrows the list, Up/Down
  choose, Enter or Tab inserts (one Undo step), Esc closes. Words are built on
  a worker per document revision, so typing never waits; Vietnamese NFC and
  NFD words are found as typed.
- Compare two tabs (F2 `compare-tabs`): the active tab against the previous
  one, as a read-only unified diff in a reused tab. Removed lines are red,
  added lines green, with the changed part of each paired line highlighted.
  `n` / `p` (or F2 `compare-next` / `compare-prev`) move between changes and
  Enter opens the line in its own tab. Runs on a worker (Esc cancels); a
  bounded diff, 32 MiB per tab at most.
- Data grid review for tables. CSV/TSV (also `.psv`, `.ssv`, `.dsv`, `.tab`)
  open as an interactive grid: the separator (`,` `;` Tab `|`) and the header
  row are detected (`h` toggles it), the header and column types stay on
  screen while scrolling, and a cell cursor moves with the arrows. `s` sorts
  by the cursor column, `/` filters rows (text, `col:text`, `col>10`,
  `col=value`…), Enter opens the record panel with the full row and column
  statistics (filled/empty/distinct, min/max/mean/sum, most frequent), and
  `c`/`C` copy the cell or the row. Clicking a cell selects it; clicking a
  header sorts. Semicolon files read decimal commas (`9,5`) as numbers.
  Rows with a different field count are shown and counted instead of
  failing. Sorting and filtering run on a worker; cursor moves stay under
  20 ms on 100,000 rows.
- `v` in JSON/JSONL, XML, YAML and TOML review now reaches the same grid:
  the root or largest record array (nested objects become `a.b` columns),
  the most repeated XML element (`@attr` and child columns), lists of YAML
  mappings and TOML arrays of tables.
- F2 `review-table` reviews any text as a table: logs, reports and exports
  separated by Tab, `,`, `;`, `|`, aligned columns or whitespace.
- Markdown tables follow GFM alignment, and number columns align right.
- Recent files: Ctrl+R in Open (Ctrl+O) and F2 `open-recent` list the last
  20 files opened or saved. Missing files are dimmed and Delete removes an
  entry. Only paths are stored, in `recent.toml` beside the session file;
  network paths are never checked.
- Line ending conversion: F2 `eol-lf` and `eol-crlf` rewrite every line
  ending in the document and set the newline Enter inserts. One Undo step
  restores both; a standalone CR is left alone.
- Line tools in F2: `reverse-lines`, `join-lines` (selection, or the caret
  line with the next), `tabs-to-spaces` and `leading-spaces-to-tabs` (tab
  stops counted in terminal cells). Large documents run on the worker like
  the other line tools.
- With Word wrap off, dragging a text selection to either horizontal edge
  scrolls the editor and extends the selection until the button is released
  or the line ends. [#7]

### Security
- Markdown image previews treat UNC, device and `file://host` paths
  (`\\host\share`, `//host/share`, also percent-encoded) as remote and
  never open them, so a Markdown file cannot make Windows connect to another
  machine over SMB and send the user's credentials. Verified on Windows:
  v0.1.5 opened an SMB connection for a percent-encoded UNC image; this
  version opens none (`scripts/pty_review_network.py`).

### Fixed
- Dialog titles follow their corner; an empty title drew a gap before them.
- Open file shows folders without the Windows `\\?\` prefix and keeps the
  end of a long path.
- F9 file details: the label column fits the longest label (the Vietnamese
  Undo/Redo label was cut), fields are listed without blank rows when they
  do not all fit, and the dialog is no longer empty in a 30x9 terminal.
- At 80 columns the header keeps the Settings and Info labels (it showed
  bare `F10` and `F9`), and Find/Replace keeps `Esc Close` in its hints.
- Find/Replace shows no replacement preview before a query is typed; the
  Review mode cards pad their descriptions.
- One Markdown document previews at most 64 distinct local images (64 MiB);
  repeated references to the same image are read and decoded once.
- `file:///path` image links resolve to the absolute path.
- Mermaid pie charts ignore non-finite values instead of showing `NaN%`.
- The npm launcher no longer depends on platform packages that are not on
  npm; on a platform without one it links the GitHub release, and the message
  for an omitted platform package no longer suggests installing it directly.
- Clippy is clean on Rust 1.99 (deprecated `fetch_update` replaced) while the
  1.98 minimum still builds.

## [0.1.5] — 2026-12-03

### Added
- Markdown Reader previews local images and renders supported diagrams.
- Review adds formatted, tree and table views for JSON and JSONL, table
  and record-card views for CSV and TSV, and structure and tree views for XML.

### Fixed
- Saved recovery drafts use the destination filename in the tab bar and tab
  manager, including drafts that never had an original path ([#3]).
- Markdown previews resolve relative images from the new location after Save As.
- JSON and JSONL tables render sparse records without allocating a cell for
  every empty field.
- XML Review rejects CDATA and entity references outside the root element.
- Native verification returns a failing exit code for failed checks and
  reports latency from the current run. Release planning stops if the tag
  lookup fails, and release builds run the recovery and Review PTY checks.

### Release
- Linux x64 static musl archives return alongside Windows x64.

[#3]: https://github.com/cmm-cmm/GuineaNote/issues/3

## [0.1.4] — 2026-11-29

### Added
- Settings (F10) also sets word wrap and the page map: Up/Down (or Tab)
  choose an option, Left/Right or Space change it, Enter applies all three,
  Esc keeps everything. Clicking an option toggles it; the compact layout
  fits a 30 x 9 terminal.
- Word wrap (Alt+Z, F2 `word-wrap`, `wrap = true`): long lines continue on
  the next row, breaking after whitespace and never inside a grapheme (wide
  CJK characters and ZWJ emoji move whole). Up/Down and PageUp/PageDown follow
  the rows on screen and keep the goal column; continuation rows leave the
  line number blank; the status shows Wrap. Lines over 16,384 scalars wrap by
  cells through the long-line index, so multi-MiB lines stay responsive.
- Scrolling without moving the caret: Ctrl+Up/Ctrl+Down one row,
  Alt+PageUp/Alt+PageDown half a screen sideways, and scrollbars on the editor
  border (click to jump, drag to follow). The wheel scrolls by screen rows
  with word wrap.
- Page map (Alt+P, F2 `page-map`, `page_map = true`): a miniature of the whole
  document beside the text (half blocks, shown from 50 columns), with the
  visible part highlighted; click or drag it to jump there.
- Both view options are remembered in `view.toml` beside `preferences.toml`
  (the language file keeps the format older releases read).
- `scripts/pty_view.py`: PTY probe for wrapped movement, scrolling, the page
  map and the toggles on three corpora, with screen checks and latency.
- Website https://guineanote.konexforge.com/ (English, `/vi/` Vietnamese):
  a step-by-step install guide with copy buttons for npm, the Windows zip,
  Linux, winget and Cargo, screenshots, features, keys, platforms and an FAQ.
  Structured data (SoftwareApplication, HowTo, FAQPage), `llms.txt` and
  `llms-full.txt` for search engines and AI assistants. Static files in
  `site/`, served by a Cloudflare Worker (`wrangler.toml`) that Cloudflare
  Workers Builds redeploys on every push to `main`; CI checks its version,
  links and structured data (`scripts/site/check.py`).

### Release
- Windows x64 only, like 0.1.2 and 0.1.3 (Linux x64 stays on 0.1.1): the
  first release published by the release workflow.
- Releases are published by GitHub Actions (`.github/workflows/release.yml`)
  when `main` gets a version that has no tag yet: annotated tag, GitHub
  Release with notes from this file, npm through Trusted Publishing (no
  stored token, with provenance) and winget through wingetcreate. Windows x64
  only while the Linux build checks are paused.

### Changed
- Faster width measurement: `coordinates::grapheme_cells` measures a grapheme
  without building its display string (about 7x faster than before on mixed
  Unicode text); the core layout scan, caret columns, mouse placement and
  wrapping use it.
- Mouse clicks, drag selection and gutter bookmarks map through the rows the
  last frame drew, so they stay exact with word wrap.
- README: the platform table shows the latest release per platform; a "Pick
  one" install table and links to the website; the Windows steps include the
  PATH command and a check against the release's `SHA256SUMS`.

## [0.1.3] — 2026-11-15

### Release
- Windows x64 only, like 0.1.2 (Linux x64 stays on 0.1.1): GitHub Release, npm
  and the winget submission (the pending winget pull request moves to 0.1.3).

### Fixed
- Saving no longer fails with "Recovery path belongs to another user" when
  Guinea Note runs elevated ("Run as administrator"). Windows makes the
  Administrators group the owner of new files there; the owner check now also
  accepts the default owner of the process's own new files. Foreign owners are
  still refused. Found by the new CI on the elevated Windows runner; present
  since 0.1.0.
- Session restore matches files whose saved path uses Windows 8.3 short
  names (for example a TEMP path with `RUNNER~1`); their caret position was
  not restored because the opened document carries the long name.

### Changed
- npm: the `guinea-note` page shows the GitHub README (same text and layout;
  links made absolute), with the GitHub description and topics. Platform
  packages are scoped, `@cmm_cmm/guinea-note-<platform>-<arch>`, because npm
  refused the unscoped name as spam.
- README: a Published packages table, an npm badge and "Install with npm".

## [0.1.2] — 2026-11-15

### Release
- Windows x64 only: GitHub Release, npm (`guinea-note`, `@cmm_cmm/guinea-note-win32-x64`)
  and a winget submission. The Linux build and its checks are paused for this
  version, so Linux x64 stays on 0.1.1; the npm launcher says so on Linux.
- GitHub Actions re-enabled with a check-only CI workflow (fmt, Clippy, tests
  on Windows and Linux); releases are still built and published by hand.

### Changed
- README: the release archives are the default installation and need no
  Rust toolchain; `cargo install --git` is listed as an option for
  developers who build from source.

### Fixed
- F2 action list: Enter runs the highlighted row. Typing a name that was
  also an action name (`find`, then arrows to `find-next`) ran the typed
  action instead of the highlighted one. A typed name is now the first row,
  ahead of names that start with or contain it and of description matches;
  pasting into the filter restarts the highlight at the top.
- Split view below 76 editor columns shows the review alone, as before, but
  is now read-only like a full review and Esc returns to the source. Typing
  used to edit the source that was not on screen while the status bar said
  EDIT.
- The caret stays visible while a save runs, or while a job works on another
  tab; it hid although typing was still accepted.
- Find/Replace result rows show context from the match's own line only; text
  of the neighbouring lines no longer appears beside its line number.

## [0.1.1] — 2026-11-13

### Install
- `cargo install --git https://github.com/cmm-cmm/GuineaNote --tag v0.1.1 --locked guineanote`
  (and `guinea-agent` for the Agent binaries) builds a tagged release from
  GitHub; documented in the README.

### Changed
- Dialogs no longer draw a mouse-only close mark in the top-right corner;
  Esc closes every dialog, and dialogs that need it keep their own Cancel /
  Keep working button.

### Fixed
- Windows: the editor border, file details, the large-file prompt and the
  Opening/Saving status showed paths with the internal `\\?\` prefix; paths
  are now shown as typed (`D:\notes\a.md`, `\\server\share\a.md`).

### Documentation
- README screenshots rendered from the real editor
  (`scripts/readme_screenshots.py`).

## [0.1.0] — 2026-11-13 (preview)

First public release, published as a GitHub pre-release.

### Editor
- Tabs with a one-row tab bar and tab manager (F12 / Ctrl+P), Ctrl+O file
  picker, Settings (F10, Vietnamese/English), file details (F9), F1 guide and
  F2 searchable action list showing each action's key or why it is unavailable.
- Find/Replace panel (Ctrl+F / Ctrl+H) with Match case (Alt+C), Whole word
  (Alt+W) and regular expressions (Alt+R, linear-time `regex`, `$1`/`${name}`
  replacements); Replace all is one Undo step. Mark All and bookmarks of
  marked lines.
- Editing: typing Undo groups, word motion/deletion, auto-indent, block
  indent/outdent, duplicate, move lines, whole-line cut/copy, bracketed paste;
  sort, remove duplicate/empty lines, trim trailing whitespace, UPPER/lower/
  Title case and per-language line comments from F2.
- Bookmarks (Ctrl+F2, Alt+F2 / Shift+F2, gutter click), smart highlighting of
  the selected word, bracket pair highlight, go to line (Ctrl+L / Ctrl+G).
- Session restore of open files, carets and the active tab
  (`session = false` disables it).
- Read-only formatted previews (Markdown, JSON, CSV, XML, TOML, YAML, …) as a
  split or a linked tab; multi-line syntax highlighting.
- System clipboard (Windows API; xclip/xsel/wl-clipboard on Linux), opt-in
  OSC 52, internal fallback. Optional mouse with keyboard alternatives.
- Opt-in Agent CLI (`guineanote-agent`) and MCP server (`guineanote-mcp`)
  editing live documents at an expected revision under a read-only lease.

### Data safety
- Strict UTF-8 with BOM, LF/CRLF/mixed newlines and untouched bytes
  preserved; atomic saves with external-change conflict checks; checksummed
  crash-recovery drafts (offered once even after a crash during handoff).

### Responsiveness
- Long lines indexed on a worker; large line/case/comment tools run on a
  worker and Esc cancels them with text and history unchanged.
- Keys and pastes typed while a file opens or a tool runs are queued and
  applied in order (bounded, refused loudly when full) instead of dropped;
  a job pauses only its own tab. Quit/Close pressed during a save wait for
  it (Esc withdraws; a failed save closes nothing) instead of being refused.
- Undo charged by the memory each step adds: six whole-file steps of a
  10 MiB file fit the 64 MiB history budget.
- Latency gate: every measured interaction above 50 ms is investigated;
  verified natively on Windows/ConPTY and Linux x86_64 (container).

### Fixed during verification
- Session restore on Windows lost carets and the active tab (verbatim
  `\\?\` paths never matched).
- Whole-document line tools selected the whole result (the next key replaced
  the file) and sorted the empty line after a final newline to the top.

### Packaging
- Windows binaries link the C runtime statically; Linux release binaries
  are static musl executables; `scripts/release/notices.py` generates
  `THIRD_PARTY_NOTICES.txt`.
- Reproducible archives with `SHA256SUMS` and `release-manifest.json`
  (`scripts/release/package.py`); prepared, not yet submitted, winget
  manifest (`cmm-cmm.GuineaNote`) and npm packages (`guinea-note`).

### Community
- Public repository with a Code of Conduct (Contributor Covenant 2.1),
  contributing guide, security policy (private vulnerability reports),
  support page, issue forms and a pull request template.
- README rewritten for the public repository, with the Guinea Note banner;
  mascot icons (PNG, ICO, SVG) in `icon/`.

[0.5.0]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.5.0
[0.4.4]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.4.4
[0.4.3]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.4.3
[0.4.2]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.4.2
[0.4.1]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.4.1
[0.4.0]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.4.0
[0.3.1]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.3.1
[0.3.0]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.3.0
[0.2.4]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.2.4
[0.2.3]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.2.3
[0.2.2]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.2.2
[0.2.1]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.2.1
[0.2.0]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.2.0
[0.1.11]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.1.11
[0.1.10]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.1.10
[0.1.9]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.1.9
[0.1.8]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.1.8
[0.1.7]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.1.7
[0.1.6]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.1.6
[0.1.5]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.1.5
[#7]: https://github.com/cmm-cmm/GuineaNote/issues/7
[0.1.4]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.1.4
[0.1.3]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.1.3
[0.1.2]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.1.2
[0.1.1]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.1.1
[0.1.0]: https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.1.0
