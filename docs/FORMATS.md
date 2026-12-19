# Source formats and read-only review

F8 offers Split or a linked, read-only Review tab. Split uses two panes from
76 available columns; narrower areas show review full-width and read-only (the
source is not on screen, so it is not edited) until the layout is wide again.
F6/F7 switch tabs; Esc returns from review to its source. F2 accepts `source`, `split`,
`review` / `review-tab`, `preview` (chooser) and `review-table` (any text as a table). F9 opens language Settings
with Apply/Cancel and persisted preferences; an explicit config language takes
precedence, and `--language vi` / `--language en` overrides both.

| Format | Detection | Review |
| --- | --- | --- |
| Markdown | md, markdown, mdown | Embedded HTML read as layout (`<p>`, `<div>`, `<br>`, `<details>`/`<summary>`, `<kbd>`, `<b>`/`<i>`/`<code>`, entities; comments hidden), remote badges and images shown as one-line chips (a remote image alone in its paragraph keeps its card), contents navigation, heading cards, reading/task/media statistics, callouts, numbered code cards, aligned tables, links and footnotes, offline local & inline `data:image/...` image previews (PNG/JPEG/GIF/WebP/BMP half-block truecolor + monochrome fallback, offline SVG primitives incl. polygon/polyline) and rendered diagrams & charts (Mermaid flowchart/sequence/state/pie/xychart-beta/gantt/mindmap/timeline/class/ER, Graphviz DOT, `chart`/`bar`/`sparkline` blocks, ASCII/box art) |
| JSON | json, geojson, topojson, webmanifest, har, jsonld | Visual summary card (type, nodes, depth), mode pill header, colorized formatted view, visual tree view (`v`), data grid (`v`: the root array or the largest record array, nested objects flattened to `a.b` columns, or key/value/type rows) and navigable structure outline (`Alt+M` / `Tab`); invalid JSON reports an error |
| JSON5 / JSONC | json5, jsonc | Formatted JSON5, comments/trailing commas/unquoted keys/hex/NaN/Infinity accepted; JSONC uses the JSON5 superset |
| JSON Lines | jsonl, ndjson | Each nonempty physical line is parsed as a separate JSON record; record number on errors; formatted, tree and data grid (`v`) views plus record outline |
| XML | xml, svg, xsd, xsl, xslt, xaml, csproj/vbproj/fsproj/vcxproj/proj, props, targets, resx, nuspec, plist, kml, gpx, rss, atom, wsdl, xlf/xliff, xhtml; a leading `<?xml` declaration in a generic or extensionless file | Visual summary card (root, elements, attributes, depth, namespaces), mode pill header, colorized tag/attribute structure view, compact data tree view (`v`) with sibling connectors, data grid (`v`: the most repeated element with attributes or children; `@attr`, `child` and `child/sub` columns) and navigable element outline (`Alt+M` / `Tab`); checks matching end tags, attributes and one complete root |
| CSV / TSV | csv, psv, ssv, dsv, scsv / tsv, tab | Interactive data grid with mode pill header: separator detected (`,` `;` Tab `\|`; decimal commas in `;` files), header row detected (`h` toggles), sticky header with inferred column types (`int`/`num`/`bool`/`date`/`text`), cell cursor, sort (`s`), filter (`/`), record panel with column statistics (Enter), copy (`c`/`C`), semantically colored untruncated record cards (`v`) and column outline (`Alt+M` / `Tab`); rows with a different field count are shown and counted |
| TOML | toml, Cargo.lock, poetry.lock, uv.lock, pdm.lock, Pipfile | Mode pill header, parsed/formatted text with key/value colors; data grid (`v`) for arrays of tables |
| YAML | yaml, yml, cff, .clang-format, .clang-tidy, .yamllint; a leading `%YAML` directive in a generic or extensionless file | Visual summary card (documents, nodes, depth), mode pill header, parsed/formatted YAML with key/value colors, visual tree view (`v`), interactive data grid (`v`) for lists of mappings or several documents, navigable structure/columns outline (`Alt+M` / `Tab`), multiple documents, anchors/aliases, parser depth/repetition limits retained |
| SQL | sql | Summary card (statements by kind), tables read and written with use bars, checks (UPDATE/DELETE without WHERE, DROP/TRUNCATE, `= NULL`, JOIN without ON, SELECT *, LIMIT without ORDER BY, INSERT without columns, unclosed parentheses, strings and comments), a card per `CREATE TABLE` (types, PK, NOT NULL, UNIQUE, defaults, references, indexes, `ALTER TABLE … ADD`) with relations, statements laid out clause by clause with line numbers, and `INSERT … VALUES` rows as a data grid (`v`); outline of sections, tables and statements. Strings, quoted names, `$$` bodies, `BEGIN … END` and T-SQL `GO` are understood; nothing is run |
| Log | log | Summary card (lines per level, first → last timestamp), level bars, errors and warnings listed and in the outline (`Alt+M`, `]` / `[`), and every line with its timestamp dimmed and its level coloured; stack traces and untimed lines take the level of their entry. ISO, syslog, Apache/nginx, `level=` / JSON fields and `E/W/I/D` styles |
| Raw data | any text, F2 `review-table` | Logs, reports and exports as a data grid: Tab, `,`, `;`, `\|`, columns aligned with two or more spaces, or whitespace-separated fields (the last column keeps the rest of the line) |
| ENV | .env, .env.*, *.env | Literal key/value review, export, quotes, multiline quoted values, line numbers, comments and duplicate keys |
| INI | ini, inf, cnf, desktop, systemd units (service, socket, timer, mount) | Sections, key=value/key:value, line numbers, duplicate keys retained |
| Properties | properties | Fields, escaped key separators and continuation lines; escapes displayed literally |
| Config | config, cfg, conf, rc, .editorconfig, .gitconfig, .npmrc, .yarnrc, .eslintrc, .babelrc, .prettierrc, .gitmodules, .flake8, .pylintrc, .coveragerc, .pypirc, config/settings names | Infer XML, JSON5/JSONC, JSON arrays, YAML or INI; unfamiliar dialects retain a highlighted source review |
| Notebook | ipynb | nbformat 4: Markdown/code/raw cells, saved text outputs and errors; image/HTML payloads stay in source |
| All other UTF-8 source/text | Any extension or no extension | Editable text and read-only source review; generic lexical colors for unknown code extensions, shebang detection for extensionless scripts |

The interface and Review use only characters of the terminal's default
font. The terminal profile
provides the typeface for every screen, including the text in the editor and
Review. GitHub alerts are named and colored per kind; Mermaid icon tokens are
left out of labels. The document text is never changed.

## Key/value colors

TOML, YAML, XML/HTML, INI, Config, Properties, ENV, SQL and Dockerfile have
their own lexers, used by the editor and by the review. Keys are a separate
color (sky blue; light cyan in 16-color terminals). Values are colored by
type: strings green, numbers, dates and booleans/null amber, comments muted
italic.

- **TOML:** `[table]` and `[[array]]` headers, bare, dotted and quoted keys
  (also inside inline tables), escapes, dates and times, multi-line `"""` /
  `'''` strings across lines.
- **YAML:** keys with dashes, dots, spaces or quotes; `#` starts a comment only
  at the line start or after a space (so URL fragments stay in the value);
  anchors, aliases and tags; `---` / `...` markers and `%` directives; flow
  `{key: value}` maps; `|` / `>` block scalars, whose more indented lines stay
  string text even when they contain `key:`.
- **XML/HTML:** tag names, attribute keys and values, entities, `<?…?>`,
  `<!DOCTYPE>`, comments, CDATA, and tags or attribute values that continue
  on the next line. Element text stays plain.
- **INI family:** `[section]` headings, keys up to `=` / `:` (properties also
  split on a space; config files accept `Key value`), `;`, `#` and (properties)
  `!` comments, inline comments after a space, `${VAR}` / `$VAR` references,
  `export` in ENV files and properties continuation lines. INI and config
  quoted values are literal, so `"C:\new"` shows no escape.
- **Config files:** `key value;` directives with `;`, `{` and `}` as
  punctuation (nginx), `<Section>` lines as tags (Apache), `Key value` (SSH).
  A `.config` file starting with `<` is XML (web.config); one starting with
  `{` is JSON5/JSONC (`.eslintrc`, `.babelrc`).
- **Docker Compose:** `compose.yaml` and `docker-compose*.yml` are YAML.
  `${VAR}` / `${VAR:-default}` / `$VAR` interpolation is marked in values, and
  `- NAME=value` list items (environment, build args) show a key and a value.
- **Dockerfile:** instructions, `AS` stage names, `--flag=value` options,
  `KEY=value` pairs (ENV, ARG, LABEL), references, exec-form arrays, parser
  directives (`# syntax=`) and `RUN … \` continuation lines.
- **SQL:** case-insensitive keywords, data types, functions (`COUNT(`),
  `NULL` / `TRUE` / `FALSE`, strings with `''` and `N'…'` / `E'…'`, quoted
  identifiers (`"…"`, `` `…` ``, `[…]`) and qualified column names,
  parameters (`:name`, `@var`, `$1`, `?`), operators, `--` / `#` comments and
  `/* … */` comments across lines.

JSON keeps its keys in the key color, and `true`, `false` and `null` are
colored as values. The review uses the same colors in the JSON tree, the XML
structure and tree views and the INI/ENV/Properties field lists. Multi-line
state is computed per tab in the background, at most 512 Ki scalars and 6 ms
per frame. Lines whose state is not known yet show without color until the
scan reaches them.

## Parse errors

When the data does not parse, the review shows the parser message and its
location (`Line 3, column 5`). Below that it shows the source lines around the
error with their colors, the failing line marked `▶` and a caret under the
column. Locations come from `line N, column M` messages (JSON, JSON5, TOML,
YAML), JSON Lines record numbers, XML byte offsets (including attribute
errors) and INI line numbers. A message without a location shows only the
message. The source is never changed; the review refreshes when the data parses
again.

Review never rewrites document bytes, changes the source selection, or resets
undo history. Fix invalid data in source/split to refresh the review. JSON
preserves object insertion order and arbitrary-precision number representations;
duplicate object keys follow the parser's last-value behavior. XML text is
shown as structure and can normalize display indentation; source stays exact.
DTD/external entities are never loaded. Markdown HTML stays literal (except local `<img>` preview cards); remote links and images are never opened or downloaded, and code is never executed. Local image previews are read offline with strict size/dimension limits (10 MiB / 8192×8192 for raster, 2 MiB for SVG; per document at most 64 distinct files and 64 MiB, and a repeated image is read once). UNC, device and `file://host` paths (`//host/…`, `\\host\…`, also percent-encoded) count as remote, so Windows never opens an SMB connection for a preview.

The data grid (CSV/TSV, raw data, and the `v` grid of JSON/JSONL, XML,
YAML and TOML) is built once per revision on a worker; frames draw only the
visible cells, so moving the cursor or scrolling columns never re-parses.
Columns are as wide as their content (40 cells maximum); a cell clips with
an ellipsis and the record panel (Enter) shows the full value (8 wrapped
lines per field) with the column's filled/empty/distinct counts,
min/max/mean/sum and most frequent values. Sorting is stable, numeric for
number columns, empty cells last; the filter matches any cell
case-insensitively, or one column with `col:text`, `col=v`, `col!=v`,
`col>n`, `col<n`, `col>=n`, `col<=n` (numbers compare numerically, other text
in order, so ISO dates work). Sorting and filtering run on a worker; the row
order is kept per tab. The grid stores at most 100,000 rows, 2,000,000 cells,
256 columns and 24 MiB of cell text and says so when the source has more;
the source is never changed. Markdown tables use
borders, GFM alignment (`:--`, `:-:`, `--:`; unaligned number columns align
right) and alternating row backgrounds. They display up to
12 fitting columns, 10,000 rows and 8 wrapped lines per cell; the full content
remains in source. Markdown block collection is bounded to 100,000 events / an
approximately 2 MiB text budget, and the outline to 2,000 headings. These are
display limits; review never edits the document.

Source detection and lightweight line-local syntax also support Rust, Python,
JavaScript, TypeScript, Go, C, C++, C#, Java, Kotlin, Swift, Ruby, PHP, Lua,
Shell, PowerShell, SQL, HTML, CSS/SCSS/SASS/LESS, Dockerfile, Makefile, Diff and
GraphQL. Names/extensions are case-insensitive. Fenced Markdown uses the same
alias registry (for example `rust`, `rs`, `typescript`, `bash`, `json`).
Additional named source aliases include Dart, Zig, Nim, R, Julia, Scala,
Haskell, Clojure/EDN, Elixir, Erlang, F#, OCaml, Perl/Raku, Lisp/Scheme,
Objective-C/MATLAB, Fortran, Assembly, Pascal, Verilog/VHDL, Batch, CMake,
Nix, HCL/Terraform, Protocol Buffers, Solidity, Vue, Svelte, Astro, LaTeX,
Typst and templates. Common special filenames and Python/Node/Shell/Ruby/Perl/
PowerShell shebangs are recognized without requiring a filename extension.

All UTF-8 programming files can be opened, edited and reviewed. Unknown
extensions use generic strings/numbers/keywords/comments; plain text stays
plain. Language support here means detection
and lightweight coloring, not a full grammar, compiler, LSP or formatter.

Textual formats are editable in UTF-8, UTF-16 and the legacy code pages of F2
Encoding (see [FILE_SAFETY](FILE_SAFETY.md)). Binary XLSX, PDF and databases do
not become editable just because their extension is recognized.
Existing strict UTF-8/BOM, newline, conflict and save protections still apply.

Parsing uses [pulldown-cmark](https://docs.rs/pulldown-cmark/0.13.6/pulldown_cmark/),
[serde_json](https://docs.rs/serde_json/1.0.154/serde_json/),
[quick-xml](https://docs.rs/quick-xml/0.42.0/quick_xml/) and
[csv](https://docs.rs/csv/1.4.0/csv/). Parsing/wrapping runs in a worker; results
are keyed by document, revision, viewport width, language and table position.
Stale results never replace source or a newer review.

YAML uses serde-saphyr 2.1.1 with normalized review serialization; comments/
anchor presentation can differ from source. Its depth/node/alias budgets stay
enabled. Unsupported custom tags are rejected; include/property resolvers are
not installed. Ordered generic values retain mapping order, complex keys and
non-finite numbers without a libyaml dependency.
JSON5 uses json5 1.3.7 with a nesting preflight capped at 128 that respects
strings and comments. These views normalize data presentation and never replace
the source. Notebook cells and stored outputs are never executed; image/HTML
payloads are not embedded. ENV variables are never loaded, interpolated or
exported into the process, and commands/config directives are never executed.
INI/Properties values are literal text, not an evaluation of a tool's runtime
configuration. Generic config fallback is not structural validation of every
possible config dialect.

Parser references: [serde-saphyr](https://docs.rs/serde-saphyr/2.1.1/serde_saphyr/)
and [json5](https://docs.rs/json5/1.3.7/json5/).
