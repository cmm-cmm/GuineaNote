# AI local

Guinea Note gửi prompt tới một server AI đang chạy trên **chính máy của bạn**
hoặc trên **máy khác trong mạng nội bộ** (ví dụ laptop gọi tới máy bàn có GPU
ở `192.168.1.20`): LM Studio, Ollama, llama.cpp server hoặc server khác nói
API chat của OpenAI, rồi đổ câu trả lời vào một tab mới. Không có API trên
internet, không có khóa API, không nhúng hay tải model: dữ liệu không ra khỏi
máy bạn và mạng nội bộ của bạn.

Tính năng **tắt sẵn**. Bật trong Thiết lập (F9) › **4 AI local**.

## Bật lên

1. Mở server và nạp một model:
   - **LM Studio:** tab Developer › Start Server (cổng 1234).
   - **Ollama:** chạy sẵn dưới dạng dịch vụ (cổng 11434); `ollama pull qwen2.5:3b`
     để có model.
   - **llama.cpp:** `llama-server -m model.gguf` (cổng 8080).
2. F9 › **4 AI local**. Guinea Note tự dò ba cổng trên `127.0.0.1` và liệt
   kê server nào trả lời, cùng các model của nó.
3. Bật **AI local**, chọn **Server** và **Model** (← →), bấm **T** để gửi thử
   một câu ngắn, rồi **Enter** để áp dụng.

Server ở cổng khác: **A** rồi gõ địa chỉ, ví dụ `http://127.0.0.1:5001/v1`.
**R** dò lại.

## Server ở máy khác trong mạng nội bộ

Hợp khi bạn viết trên laptop còn model chạy ở máy bàn hoặc máy chủ trong nhà,
văn phòng. Laptop không cần cài gì thêm và không cần quyền quản trị.

1. **Trên máy chạy model**, cho server nhận kết nối từ mạng nội bộ (mặc định
   cả ba chỉ nghe trên chính máy đó):
   - **LM Studio:** tab Developer › Server Settings › bật **Serve on Local
     Network**, rồi Start Server.
   - **Ollama:** đặt biến môi trường `OLLAMA_HOST=0.0.0.0` rồi khởi động lại
     Ollama (Windows: Settings › Environment Variables, thoát Ollama ở khay
     hệ thống rồi mở lại).
   - **llama.cpp:** `llama-server -m model.gguf --host 0.0.0.0`.
   - Lần đầu, tường lửa Windows trên máy đó có thể hỏi cho phép ứng dụng vào
     mạng: chọn **Private network**.
2. Xem địa chỉ LAN của máy đó (Windows: `ipconfig`, dòng IPv4 Address; macOS
   hoặc Linux: `ip addr`), ví dụ `192.168.1.20`.
3. **Trên laptop:** F9 › **4 AI local** › hàng **Server** › **A**, gõ
   `http://192.168.1.20:11434` (Ollama), `:1234` (LM Studio) hoặc `:8080`
   (llama.cpp). Enter: Guinea Note gọi thử địa chỉ đó và liệt kê model.
4. Chọn model, **T** gửi thử, **Enter** áp dụng.

Guinea Note **không quét** mạng nội bộ: chỉ dò ba cổng trên máy này và đúng
địa chỉ bạn đã nhập. Mang laptop ra khỏi nhà, địa chỉ đó vẫn được giữ; F9 chỉ
báo không thấy server và liệt kê server trên máy này nếu có, không tự đổi.

**Địa chỉ được nhận:**

| Loại | Ví dụ |
| --- | --- |
| Chính máy này | `127.0.0.1`, `::1`, `localhost` |
| Mạng nội bộ IPv4 | `192.168.x.x`, `10.x.x.x`, `172.16.x.x` tới `172.31.x.x`, `169.254.x.x` |
| VPN riêng (Tailscale, ZeroTier dải 100.64/10) | `100.64.x.x` tới `100.127.x.x` |
| IPv6 nội bộ | `[fd12:3456::7]` (dải `fc00::/7`) |
| Tên máy trong mạng | `may-ban`, `may-ban.local`, `ai.lan`, `nas.home.arpa`, `box.internal` |

Địa chỉ IP công khai, tên miền internet (`api.openai.com` …), `0.0.0.0` và
`https://` bị từ chối trước khi gửi gì. Tên máy chỉ được tra khi bắt đầu một
yêu cầu, và mọi địa chỉ nó trả về đều phải thuộc các dải trên; nếu không, yêu
cầu bị từ chối. Địa chỉ IP thì không tra gì cả.

Prompt đi qua mạng bằng `http://` thường, **không mã hóa**: chỉ dùng trong
mạng bạn tin cậy (nhà, văn phòng, VPN riêng), không dùng Wi-Fi công cộng.
F9 nhắc điều này khi server ở máy khác.

## Dùng

| Việc | Phím | Lệnh F2 |
| --- | --- | --- |
| Gửi tab prompt tới AI local (hoặc thao tác nhanh ở tab khác) | **Alt+Shift+R**, hoặc nút **Chạy AI** trên thanh prompt | `ai-run` |
| Chọn ngữ cảnh cho prompt (ở tab prompt hoặc tab trả lời) | **Alt+Shift+X**, hoặc nút **Ngữ cảnh: …** | `ai-run-with` |
| Qua lại giữa prompt và câu trả lời của nó | **Alt+Shift+G**, hoặc liên kết trên viền trên | `ai-link` |
| Hủy câu trả lời đang chạy | **Esc** trong tab trả lời, hoặc Alt+Shift+R lần nữa | `ai-cancel` |
| Xem phần suy nghĩ của câu trả lời (khi F9 chọn Giữ) | | `ai-thinking` |
| Thêm hoặc sửa ngữ cảnh | **E** trong F9 › AI local | `edit-ai-contexts` |
| Mở thẳng mục AI local của Thiết lập | | `ai-settings` |

Thanh trên cùng của tab prompt có nút **Chạy AI Alt+Shift+R** (màu riêng; đang
chạy thì thành **Dừng AI** màu đỏ) cạnh **Chép prompt Alt+Shift+C**, và nút
**Ngữ cảnh: …** mở hộp chọn ngữ cảnh: mỗi ngữ cảnh có một dòng mô tả, ngữ cảnh
đang dùng được đánh dấu **● đang dùng**, ngữ cảnh không suy nghĩ có nhãn
**nhanh**. **Enter** chọn và chạy luôn, **Space** chỉ chọn. Lựa chọn được ghi
vào dòng `context:` ở đầu prompt (một bước Hoàn tác), nên nút, lần gửi sau và
file đã lưu luôn khớp nhau.

**Ở tab prompt** (`*.prompt.md`): Alt+Shift+R gửi đúng prompt mà Chép prompt
(Alt+Shift+C) sẽ chép: biến đã điền (còn biến trống thì hộp điền biến mở
trước), file `{{file:…}}` đã chèn, cùng luật không chèn file bí mật.

**Ở tab khác:** Alt+Shift+R mở hộp **thao tác nhanh** trên vùng chọn (không
chọn gì thì cả file, tối đa 256 KiB):

1. Tóm tắt
2. Trích ý chính
3. Dịch sang tiếng Việt
4. Dịch sang tiếng Anh
5. Sửa câu chữ
6. Viết thành prompt
7. Giải thích
8. Sửa JSON lỗi
9. Tự gõ chỉ dẫn

Mỗi thao tác gửi kèm ngữ cảnh hợp với nó (mục dưới), nên model nhỏ trả lời
gọn và đúng việc hơn.

**Thay vào bản gốc:** khi câu trả lời của thao tác nhanh xong (ví dụ Sửa câu
chữ, Dịch, Sửa JSON lỗi), **Alt+Shift+A** trong tab trả lời (F2 `ai-apply`)
thay đúng đoạn đã gửi (vùng chọn, hoặc cả file) bằng câu trả lời, trong một
bước Hoàn tác, rồi chuyển về tab gốc với đoạn mới được chọn; Ctrl+Z trả lại
như cũ. Khối ```` ``` ```` mà model bọc quanh cả câu trả lời được bỏ đi, ngắt
dòng theo kiểu của file (LF/CRLF) và đoạn giữ nguyên dấu xuống dòng ở cuối
như bản gốc. Chỉ thay khi đoạn gốc **chưa đổi** từ lúc gửi; nếu đã sửa thì
Guinea Note từ chối và nhắc gửi lại. Mỗi câu trả lời thay được một lần.

## Ngữ cảnh

Ngữ cảnh là một chỉ dẫn hệ thống (system prompt) ngắn cho một loại việc, kèm
nhiệt độ và việc model có được suy nghĩ trước hay không. Chỉ dẫn gọn giúp
model local đi thẳng vào việc; việc không cần suy luận (dịch, tóm tắt, sửa câu
chữ, dữ liệu) thì yêu cầu model **bỏ phần suy nghĩ**, vốn chiếm phần lớn thời
gian chờ với model suy luận.

| id | Tên | Dùng cho | Suy nghĩ |
| --- | --- | --- | --- |
| `default` | Mặc định | Trả lời thẳng, gọn, cùng ngôn ngữ với bạn | để model quyết |
| `translate` | Dịch | Tiếng Việt sang tiếng Anh, ngôn ngữ khác sang tiếng Việt; giữ định dạng | tắt |
| `prompt` | Viết prompt | Biến yêu cầu hoặc bản nháp thành prompt rõ ràng (vai trò, nhiệm vụ, ngữ cảnh, ràng buộc, định dạng), chỗ thiếu thành `{{biến}}` | để model quyết |
| `summarize` | Tóm tắt | Tóm tắt trung thành, giữ số liệu và tên | tắt |
| `proofread` | Sửa câu chữ | Sửa chính tả, ngữ pháp, câu vụng; giữ ý và ngôn ngữ | tắt |
| `explain` | Giải thích | Giải thích văn bản, dữ liệu hay code bằng lời dễ hiểu | để model quyết |
| `data` | Dữ liệu / JSON | Sửa, chuyển, trích dữ liệu; chỉ trả kết quả hợp lệ | tắt |

- **Tab prompt** dùng ngữ cảnh ghi trong phần đầu của prompt, ví dụ
  `context: translate` (nhận cả `dich`, `Dịch`, `viet-prompt` …); không ghi thì
  dùng **Ngữ cảnh mặc định** chọn trong F9 › AI local. Alt+Shift+X đổi ngữ
  cảnh của prompt. Dòng `context:` ghi tên không có thì nút hiện tên đó màu
  đỏ, và khi gửi Guinea Note mở hộp chọn thay vì tự lấy ngữ cảnh mặc định.
- **Cách ghép vào prompt:** ngữ cảnh đi trong tin nhắn hệ thống (`system`),
  prompt là tin nhắn của bạn. Model có template không nhận tin nhắn hệ thống
  (Gemma 2 …) thì Guinea Note tự gửi lại với ngữ cảnh đặt trước prompt.
- **Tắt suy nghĩ** được gửi qua `chat_template_kwargs.enable_thinking = false`:
  llama.cpp server và vLLM làm theo, server khác bỏ qua (khi đó phần suy nghĩ
  vẫn bị ẩn như dưới). Server nào từ chối trường này thì Guinea Note tự gửi lại
  một lần không có nó.
- **Ngữ cảnh của bạn:** F9 › AI local › **E** (hoặc F2 `edit-ai-contexts`) mở
  `ai-contexts.toml` cạnh `preferences.toml`, lần đầu kèm mẫu có chú thích.
  Lưu là áp dụng ngay. Cùng `id` với ngữ cảnh có sẵn thì thay ngữ cảnh đó;
  tối đa 16 ngữ cảnh.

```toml
[[context]]
id = "email"
name = "Email reply"
name_vi = "Trả lời email"
description = "A short, polite reply"          # dòng mô tả trong hộp chọn
description_vi = "Trả lời ngắn, lịch sự"
system = """
Write a short, polite email reply to the message the user gives you.
Reply in the language of that message. Output only the email.
"""
temperature = 0.5   # tùy chọn, 0 tới 2
thinking = false    # yêu cầu model trả lời luôn, không suy nghĩ trước
```

Chỉ dẫn có sẵn viết bằng tiếng Anh vì model nhỏ làm theo tiếng Anh tốt nhất
và tốn ít token hơn; mỗi chỉ dẫn đều yêu cầu trả lời bằng ngôn ngữ của bạn.

Bảng dữ liệu đã có phím **p** gửi các dòng đang lọc vào tab prompt, nên dữ
liệu thô đi thẳng vào luồng này: lọc bảng › **p** › Alt+Shift+R.

## Tab trả lời

- Tên tab `AI · <tên prompt>`; dòng trạng thái ghi model, ngữ cảnh, thời gian
  và dung lượng đã nhận. Lần đầu gửi, Ollama có thể mất một lúc để nạp model
  (trạng thái ghi "đang chờ trả lời").
- Tab mở ở **chế độ xem Markdown** (tiêu đề, danh sách, bảng hiện trực quan).
  Khi AI đang trả lời, chữ **chảy dần ra đã định dạng sẵn**, dưới tiêu đề cho
  biết AI đã làm xong bước nào, đang ở bước nào (chuẩn bị, suy nghĩ, trả lời),
  mất bao lâu, và một thanh loading có vệt sáng trôi qua lại, mỗi bước một
  màu. Trước khi có chữ đầu tiên, một thẻ ghi prompt, ngữ cảnh, model và số
  token đã gửi. Với llama.cpp server, thanh này cho biết đã đọc bao nhiêu
  phần trăm prompt. Chữ đã hiện thì đứng yên: hết trang mới lật nửa trang, bảng hiện
  khi đã rõ các cột. Cuộn lên thì khung nhìn ở yên chỗ đó, bấm End để theo
  tiếp.
- **Đổi giữa xem và thô ngay trên tab:** bấm **F8** hoặc nút `Xem  Thô` ở góc
  phải viền trên, cả khi AI đang trả lời; không mở thêm tab. Muốn xem hai bên
  cùng lúc: F2 `split`. Lần gửi lại giữ chế độ bạn chọn.
- Câu trả lời bị cắt, bị hủy hoặc server dừng giữa chừng có tiêu đề đỏ **TRẢ
  LỜI CHƯA TRỌN** và không thay được vào bản gốc; Alt+Shift+R gửi lại.
- Tiêu đề **MODEL CHỈ ĐỌC …/… TOKEN**: prompt dài hơn ngữ cảnh của model và
  server đã lặng lẽ cắt bớt (Ollama mặc định 4.096 token khi card đồ
  họa có dưới 24 GB). Tăng ngữ cảnh ở
  server (Ollama: Settings › Context length hoặc `OLLAMA_CONTEXT_LENGTH`; LM
  Studio: Context Length khi nạp model; llama.cpp: `-c`) hoặc gửi ít hơn.
- Xong thì tiêu đề ghi ngữ cảnh, model và thời gian của câu trả lời;
  **Alt+Shift+G** về prompt, **Alt+Shift+X** hỏi lại với ngữ cảnh khác.
- Trong chế độ xem, **Ctrl+C chép toàn bộ câu trả lời** (dạng Markdown).
- Tab chỉ đọc khi đang nhận chữ; xong thì thành **bản nháp chưa lưu** bình
  thường: sửa, chép, Ctrl+S lưu, và được giữ khi thoát (hot exit) hay khôi
  phục sau sự cố như mọi tab chưa lưu.
- Gửi lại cùng prompt thì ghi đè vào tab trả lời của prompt đó, không mở thêm
  tab: Guinea Note không phải ứng dụng chat. Riêng câu trả lời bạn **đã sửa
  hoặc đã lưu** thì được giữ nguyên: lần gửi sau mở tab trả lời mới.
- Model suy luận (DeepSeek R1, Qwen3, Gemma …): phần suy nghĩ **không bao giờ
  ghi vào tab trả lời**. Guinea Note nhận ra nó qua trường `reasoning_content`
  / `reasoning`, khối `<think>…</think>`, khối chỉ có thẻ đóng `</think>` (khi
  template của model tự mở thẻ), và đoạn mở đầu bằng "Thinking Process:" hay
  "Quá trình suy nghĩ". Trong lúc model suy nghĩ, dòng trạng thái ghi "model đang
  suy nghĩ (ẩn)" cùng dung lượng. F9 › **Phần suy nghĩ** › **Giữ để xem** thì
  F2 `ai-thinking` mở phần đó trong một tab riêng.
- Giới hạn: prompt tối đa 4 MiB, câu trả lời tối đa 4 MiB; một câu trả lời
  chạy tại một thời điểm.

## Riêng tư và an toàn

- Chỉ gọi `http://` tới máy này hoặc máy trong mạng nội bộ (bảng ở trên).
  Địa chỉ công khai, tên miền internet và `https://` bị từ chối **mà không
  tra DNS**. Không đọc biến proxy (`HTTP_PROXY`), không theo chuyển hướng.
- Không có khóa API nào để lưu.
- Không ghi nội dung prompt hay câu trả lời vào log; `GUINEANOTE_TRACE` vẫn
  chỉ ghi thời gian các bước.
- Tab trả lời là bản nháp, nên nằm trong kho khôi phục riêng tư như mọi tab
  chưa lưu.

## Thiết lập

F9 lưu lựa chọn vào `ai.toml` cạnh `preferences.toml`. Trong file cấu hình
(`--config`), bảng `[ai]` thắng `ai.toml`:

```toml
[ai]
enabled = true
endpoint = "http://127.0.0.1:11434/v1"
model = "qwen2.5:3b"
# Bỏ trống để dùng giá trị của server.
# temperature = 0.2
# max_tokens = 1024
# true: giữ phần suy nghĩ để F2 ai-thinking xem (không bao giờ ghi vào tab).
show_thinking = false
# Ngữ cảnh cho tab prompt không ghi context: (default, translate, prompt …).
context = "default"
```

## Lỗi thường gặp

| Thông báo | Cách xử lý |
| --- | --- |
| Không thấy server AI ở 127.0.0.1:1234 | Mở LM Studio / Ollama, hoặc chọn server khác trong F9 |
| Không thấy server AI ở 192.168.x.x | Máy đó đã bật server chưa, đã mở cho mạng nội bộ chưa (mục trên), tường lửa có chặn không, hai máy có cùng mạng không |
| … nằm ngoài mạng nội bộ | Địa chỉ là IP công khai hoặc tên miền internet; dùng địa chỉ LAN của máy chạy model |
| 0.0.0.0 là địa chỉ server lắng nghe | Đó là địa chỉ server in ra khi mở cho mạng; gõ địa chỉ LAN thật của máy đó |
| Server không có model "…" | F9 › AI local › chọn model khác (R để dò lại) |
| Prompt dài hơn model nhận được | Gửi ít dữ liệu hơn, hoặc tăng context length của model trong server |
| Server AI không bắt đầu trả lời sau 180 giây | Model quá lớn cho máy, hoặc server bị treo |

**WSL:** với chế độ mạng mirrored (`networkingMode=mirrored` trong
`.wslconfig`), Guinea Note trong WSL thấy Ollama trên Windows ở `127.0.0.1`.
Ở chế độ NAT mặc định, dùng địa chỉ máy Windows mà WSL thấy (dòng
`nameserver` trong `/etc/resolv.conf`, thường `172.x.x.x`) và cho Ollama nghe
trên `0.0.0.0` như mục mạng nội bộ ở trên.
