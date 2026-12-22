# Prompt AI và MCP

Guinea Note giúp viết prompt cho AI rồi đưa prompt đó cho AI theo hai cách:
chép prompt hoàn chỉnh để dán vào bất kỳ khung chat nào, hoặc để ứng dụng AI
đọc thẳng qua MCP.

## Tab prompt

Mọi file `*.prompt.md` mở ra thành **tab prompt**: tiêu đề khung là
`PROMPT AI` và một hàng phía trên cho biết số biến (và biến còn trống), số
token ước tính, số file chèn và số ký tự, kèm hai nút **Chép prompt** và
**Biến**.

| Việc | Phím | Lệnh F2 |
| --- | --- | --- |
| Tạo prompt mới (trống hoặc từ mẫu), lưu trong thư viện prompt | **Alt+Shift+P** | `new-prompt` |
| Chèn các mục của một mẫu vào tab prompt đang viết | **Alt+Shift+T** | `prompt-template` |
| Chép prompt hoàn chỉnh (đã điền biến, đã chèn file) | **Alt+Shift+C** | `copy-prompt` |
| Điền các `{{biến}}` | **Alt+Shift+V** | `prompt-variables` |
| Chèn vùng chọn (hoặc cả nội dung) của tab khác | **Alt+Shift+I** | `prompt-insert` |

Các lệnh chép, điền biến và chèn tab chỉ chạy trong tab prompt; ở file khác
dòng thông báo nhắc dùng Alt+Shift+P. Chèn tab khác tối đa 4 MiB (chọn một
phần nếu tab lớn hơn); khối chèn được rào bằng dấu ``` dài hơn mọi chuỗi ```
có sẵn trong nội dung.

### Prompt mới và mẫu

Alt+Shift+P (hoặc nút **+ Prompt** trên thanh thẻ, nút **Prompt AI mới** ở
thẻ Chào bạn) mở hộp chọn: **Trống** (trang trắng, tự viết) hoặc một mẫu
có sẵn — Có cấu trúc (vai trò, bối cảnh, nhiệm vụ, định dạng, ví dụ),
Review code, Tóm tắt, Viết lại hoặc dịch. Bấm số hoặc ↑↓ rồi Enter. Prompt
mới được đặt tên `prompt-N.prompt.md` trong thư viện; Ctrl+S lưu. Mở
Guinea Note không kèm file rồi tạo prompt thì prompt thay luôn thẻ Chào bạn.

Trong tab prompt, Alt+Shift+T chèn các mục của một mẫu tại con trỏ (không
chèn thêm phần front matter khi tab đã có nội dung).

Mẫu của riêng bạn: đặt file `*.prompt.md` vào thư mục `templates/` trong thư
viện prompt (đường dẫn hiện ở cuối hộp chọn). Tên hiện trong danh sách là
`name` (hoặc tên file), dòng mô tả là `description` trong front matter. Tối đa
40 file, mỗi file tối đa 256 KiB.

### Chép prompt

Chép prompt khi còn biến trống thì hộp điền biến mở trước; Enter điền xong là
chép luôn. Giá trị đã điền được nhớ cho tab đó tới khi đóng Guinea Note. Sau
khi chép, dòng thông báo nói prompt đã vào đâu và dài bao nhiêu token; file
chèn không được (không tìm thấy, ngoài thư mục, file bí mật …) được nêu tên và
lý do, và trong nội dung chép chỗ đó là `[đường/dẫn: lý do]`.

Chép đi đâu: bộ nhớ tạm của hệ thống khi chạy trên máy; qua SSH thì đi qua
terminal bằng OSC 52 (Windows Terminal, iTerm2, kitty, WezTerm, tmux có
`set-clipboard on` …) để về bộ nhớ tạm của máy đang ngồi. Nếu bộ nhớ tạm hệ
thống lỗi, Guinea Note thử OSC 52. Prompt lớn hơn khoảng 74 KB chỉ vào bộ nhớ
nội bộ khi đi qua OSC 52 (terminal giới hạn độ dài).

Dữ liệu từ bảng: trong bảng dữ liệu (CSV/TSV, log, bản ghi JSON/XML/YAML/TOML),
lọc (`/`) và sắp xếp (`s`) như cần rồi bấm **p**: các dòng đang hiện (tối đa
5.000) được chèn vào tab prompt đang mở, một prompt mới hoặc bộ nhớ tạm, dạng
bảng Markdown, CSV hoặc JSON (←→ đổi dạng), kèm một dòng ghi nguồn, số dòng,
số cột và bộ lọc.

Số token là **ước tính** (chữ ASCII khoảng 4 ký tự một token, chữ có dấu
khoảng 2, chữ Hán một ký tự một token); mỗi mô hình đếm khác nhau. Hàng
trên tab chỉ đếm chữ của chính prompt ("+1 file chèn" là phần cộng thêm);
số khi chép đã gồm giá trị biến và file chèn.

## Cú pháp file prompt

Một file prompt là Markdown thường. Phần đầu (front matter) không bắt buộc:

```markdown
---
name: tom-tat-doanh-thu
description: Tóm tắt doanh thu theo tháng
context: summarize
arguments:
  - name: nguoi_doc
    description: Ai sẽ đọc
  - name: giong_van
    default: ngắn gọn, rõ ràng
---
# Nhiệm vụ
Tóm tắt doanh thu cho {{nguoi_doc}}, giọng văn {{giong_van}}.

# Dữ liệu
{{file:doanh_thu.csv}}
```

- `context` (không bắt buộc) chọn ngữ cảnh khi gửi tới AI local bằng
  Alt+Shift+R: `default`, `translate`, `prompt`, `summarize`, `proofread`,
  `explain`, `data` hoặc id ngữ cảnh của bạn (xem `docs/LOCAL_AI.md`). Ứng dụng
  AI qua MCP bỏ qua dòng này.
- `{{ten}}` là một biến. Mọi biến trong nội dung đều được nhận ra, không cần
  khai báo; front matter chỉ thêm mô tả, `default` và `required: false`.
  Biến có `default` không bắt buộc điền.
- `{{file:duong/dan}}` chèn nội dung một file văn bản khi chép hoặc khi AI
  lấy prompt. Đường dẫn tương đối tính từ thư mục của file prompt; file phải
  nằm trong thư mục đó (hoặc thư viện prompt; prompt chưa lưu thì thư mục
  đang làm việc), tối đa 4 MiB tổng, và không chèn file bí mật (`.env`,
  khóa và chứng chỉ, `credentials`, `.git-credentials`, `.netrc`, `.pgpass`,
  mọi file trong `.ssh`, `.aws`, `.kube`, `.docker`, `.gnupg`).
  Trên Windows, đường dẫn mạng (`\\máy\share\…`, `//máy/share/…`,
  `\\?\UNC\…`), đường dẫn thiết bị và liên kết trỏ tới chúng bị từ chối mà
  không chạm tới mạng (chỉ phân giải đường dẫn đó thôi Windows đã kết nối
  SMB và gửi thông tin đăng nhập); ngoại lệ là chính file prompt nằm trên
  share đó.
- `\{{` viết ra `{{` nguyên văn.
- `name` mặc định là tên file bỏ `.prompt.md`. Tên chỉ giữ chữ, số, `_`, `-`,
  `.`; dấu cách và ký tự khác thành `-` (`tóm tắt.prompt.md` → `tóm-tắt`),
  tối đa 64 ký tự, để dùng được làm lệnh `/mcp__guinea-note__TEN` và URI.

## Thư viện prompt

Alt+Shift+P (`new-prompt`) lưu prompt vào thư mục `prompts/` cạnh file thiết lập:

- Windows: `%APPDATA%\GuineaNote\prompts\`
- Linux: `~/.config/guineanote/prompts/` (hoặc `$XDG_CONFIG_HOME/guineanote/prompts/`)

Biến môi trường `GUINEANOTE_PROMPTS` đổi thư mục này. File `*.prompt.md` để
ở bất kỳ đâu trong dự án cũng dùng được.

## Gửi tới AI local

Alt+Shift+R (F2 `ai-run`) gửi prompt hoàn chỉnh tới server AI chạy trên
chính máy này (LM Studio, Ollama, llama.cpp) và đổ câu trả lời vào một tab
mới. Tắt sẵn; bật trong F9 › AI local. Chi tiết: [LOCAL_AI.md](LOCAL_AI.md).

## MCP: để ứng dụng AI đọc prompt

`guinea --mcp` chạy một MCP server qua stdio, chỉ đọc. Nó đưa ra các prompt
trong thư viện và trong thư mục làm việc (sâu 4 cấp, bỏ qua thư mục ẩn,
`node_modules`, `target` …) theo ba cách, để client nào cũng dùng được:

- **MCP prompts** (`prompts/list`, `prompts/get`): biến là tham số của prompt.
- **Resources** `guinea-prompt://TEN`: nội dung Markdown gốc.
- **Tools** `list_prompts` và `get_prompt` cho client chỉ gọi tool.

Thư mục làm việc là thư mục hiện tại của client, hoặc `--root THU_MUC`. Lưu
(Ctrl+S) là AI thấy ngay bản mới; không cần mở Guinea Note.

Không cần tự gõ lệnh: Thiết lập (F9) › **M** (hoặc F2 `mcp-setup`) hiện lệnh
máy chủ (đường dẫn đầy đủ nếu `guinea` trên PATH không phải bản đang chạy),
thư viện prompt và số prompt trong đó, cùng dòng lệnh hoặc cấu hình cho từng
ứng dụng (Claude Code, Codex, Antigravity CLI, opencode, JSON `mcpServers`);
Enter chép vào bộ nhớ tạm. Đây là cách chắc chắn nhất trên Windows (xem dưới).

**Windows, bản cài bằng npm.** npm chỉ đặt `guinea.cmd` lên PATH, không có
`guinea.exe`. Claude Code, Codex và các ứng dụng khởi chạy chương trình trực
tiếp báo không tìm thấy `guinea` (opencode thì tìm được). Khi đó dùng
đường dẫn đầy đủ tới `guinea.exe` (F9 › **M** ghi sẵn), hoặc
`"command": "cmd", "args": ["/c", "guinea", "--mcp"]`. Bản zip có thư mục
nằm trong PATH thì `guinea` chạy được ở mọi ứng dụng. Trên Linux, `guinea`
cài bằng npm chạy được trực tiếp; cũng có thể thay `guinea` bằng `npx` và
thêm `-y guinea-note` trước `--mcp`.

### Claude Code

```sh
claude mcp add --scope user guinea-note -- guinea --mcp
```

Prompt hiện thành lệnh `/mcp__guinea-note__TEN`.

### Claude Desktop

`claude_desktop_config.json` (Settings › Developer › Edit Config):

```json
{
  "mcpServers": {
    "guinea-note": {
      "command": "guinea",
      "args": ["--mcp", "--root", "C:\\Users\\ban\\du-an"]
    }
  }
}
```

### Codex (OpenAI)

```sh
codex mcp add guinea-note -- guinea --mcp
```

hoặc `~/.codex/config.toml`:

```toml
[mcp_servers.guinea-note]
command = "guinea"
args = ["--mcp"]
```

### opencode

`opencode.json` trong dự án (hoặc `~/.config/opencode/opencode.json`):

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "guinea-note": {
      "type": "local",
      "command": ["guinea", "--mcp"],
      "enabled": true
    }
  }
}
```

### Antigravity (Google): CLI và ứng dụng

Antigravity CLI (lệnh `agy`) thay Gemini CLI cho người dùng cá nhân. Một
lệnh thêm Guinea Note cho cả CLI lẫn ứng dụng Antigravity, vì cả hai đọc
`~/.gemini/config/mcp_config.json`:

```sh
agy mcp add guinea-note -- guinea --mcp
```

Dấu `--` là bắt buộc: thiếu nó `agy` coi `--mcp` là tuỳ chọn của chính nó.
Trong phiên `agy`, `/mcp` mở trình quản lý MCP.

Hoặc trong ứng dụng: Agent panel › ⋯ › MCP Servers › Manage MCP Servers ›
View raw config (`mcp_config.json`):

```json
{
  "mcpServers": {
    "guinea-note": {
      "command": "guinea",
      "args": ["--mcp", "--root", "/duong/dan/du-an"]
    }
  }
}
```

### Cursor, Windsurf và client khác dùng `mcpServers`

```json
{
  "mcpServers": {
    "guinea-note": { "command": "guinea", "args": ["--mcp"] }
  }
}
```

### VS Code (GitHub Copilot)

`.vscode/mcp.json`:

```json
{
  "servers": {
    "guinea-note": { "type": "stdio", "command": "guinea", "args": ["--mcp"] }
  }
}
```

### Đã kiểm tra

| Client | Kết quả |
| --- | --- |
| MCP Inspector CLI (client tham chiếu) | prompts/list, prompts/get, resources/read, tools/list, tools/call đạt (19/12/2026, Linux) |
| opencode | `opencode mcp list`: connected (19/12/2026, Linux; 21/12/2026, Windows: đường dẫn `guinea.exe`, `guinea` của npm và `cmd /c guinea` đều connected) |
| Antigravity CLI | `agy mcp add guinea-note -- … --mcp` ghi đúng `mcp_config.json` (21/12/2026, Windows); chưa chạy phiên có mô hình |
| Gemini CLI | `gemini mcp list`: Connected (19/12/2026, Linux; nay Antigravity CLI thay thế) |
| Codex | `codex mcp add` ghi đúng cấu hình; chưa chạy phiên có mô hình |
| Claude Code | `claude mcp add` ghi đúng cấu hình; kiểm tra kết nối cần thư mục đã được tin cậy trong phiên tương tác |
| Phiên bản giao thức | 2024-11-05, 2025-03-26, 2025-06-18, 2025-11-25 đều bắt tay được |

Claude Desktop, ứng dụng Antigravity, Cursor và VS Code dùng cùng giao thức stdio
chuẩn; cấu hình ở trên theo tài liệu của từng ứng dụng, chưa chạy thử trực
tiếp.

`guineanote-mcp` (công cụ Agent đọc và sửa tài liệu đang mở) vẫn là server
riêng, xem [AGENT_USAGE.md](AGENT_USAGE.md).
