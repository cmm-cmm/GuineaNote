# AI local

Guinea Note gửi prompt tới một server AI đang chạy trên **chính máy của bạn**
(LM Studio, Ollama, llama.cpp server hoặc server khác nói API chat của
OpenAI) rồi đổ câu trả lời vào một tab mới. Không có API trên mạng, không có
khóa API, không nhúng hay tải model: dữ liệu không rời máy.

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

- Chỉ gọi `http://` tới `127.0.0.1`, `::1` hoặc `localhost`. Mọi tên máy khác
  và `https://` bị từ chối **mà không tra DNS**. Không đọc biến proxy
  (`HTTP_PROXY`), không theo chuyển hướng.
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
| Server không có model "…" | F9 › AI local › chọn model khác (R để dò lại) |
| Prompt dài hơn model nhận được | Gửi ít dữ liệu hơn, hoặc tăng context length của model trong server |
| Server AI không bắt đầu trả lời sau 180 giây | Model quá lớn cho máy, hoặc server bị treo |

**WSL:** Guinea Note trong WSL chỉ thấy Ollama chạy trên Windows khi WSL bật
chế độ mạng mirrored (`networkingMode=mirrored` trong `.wslconfig`); địa chỉ
máy chủ Windows khác 127.0.0.1 nên bị từ chối.
