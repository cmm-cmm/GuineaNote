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
| Gửi tab prompt tới AI local (hoặc thao tác nhanh ở tab khác) | **Alt+Shift+R** | `ai-run` |
| Hủy câu trả lời đang chạy | **Esc** trong tab trả lời, hoặc Alt+Shift+R lần nữa | `ai-cancel` |
| Mở thẳng mục AI local của Thiết lập | | `ai-settings` |

**Ở tab prompt** (`*.prompt.md`): Alt+Shift+R gửi đúng prompt mà Chép prompt
(Alt+Shift+C) sẽ chép: biến đã điền (còn biến trống thì hộp điền biến mở
trước), file `{{file:…}}` đã chèn, cùng luật không chèn file bí mật.

**Ở tab khác:** Alt+Shift+R mở hộp **thao tác nhanh** trên vùng chọn (không
chọn gì thì cả file, tối đa 256 KiB):

1. Tóm tắt
2. Trích ý chính
3. Dịch sang tiếng Việt
4. Dịch sang tiếng Anh
5. Sửa JSON lỗi
6. Tự gõ chỉ dẫn

Bảng dữ liệu đã có phím **p** gửi các dòng đang lọc vào tab prompt, nên dữ
liệu thô đi thẳng vào luồng này: lọc bảng › **p** › Alt+Shift+R.

## Tab trả lời

- Tên tab `AI · <tên prompt>`; dòng trạng thái ghi model, thời gian và dung
  lượng đã nhận. Lần đầu gửi, Ollama có thể mất một lúc để nạp model (trạng
  thái ghi "đang chờ trả lời").
- Tab chỉ đọc khi đang nhận chữ; xong thì thành **bản nháp chưa lưu** bình
  thường: sửa, chép, Ctrl+S lưu, và được giữ khi thoát (hot exit) hay khôi
  phục sau sự cố như mọi tab chưa lưu.
- Gửi lại cùng prompt thì ghi đè vào tab trả lời của prompt đó, không mở thêm
  tab: Guinea Note không phải ứng dụng chat.
- Model suy luận (DeepSeek R1, Qwen3 …): phần suy nghĩ bị bỏ, hoặc trích ở đầu
  câu trả lời nếu bật **Phần suy nghĩ** trong F9.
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
show_thinking = false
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
