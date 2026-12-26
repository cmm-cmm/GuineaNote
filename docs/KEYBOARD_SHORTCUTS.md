# Phím tắt trong giao diện Guinea Note — bảng phím v1

Bảng phím v1 được chốt ngày 12/11/2026. Nguồn duy nhất là
`crates/guinea-tui/src/commands.rs`: bộ điều phối phím, danh sách **F2**, phím
chuyển thẻ trong hộp thoại và các test tài liệu cùng đọc bảng này. Test bảo đảm:
không có hai thao tác trùng phím; phím chính của mỗi thao tác truyền được qua
terminal (không phải Ctrl+Shift+chữ, không phải Ctrl+M/I/[/J); hướng dẫn F1 Việt/Anh
nhắc đến mọi phím chính.

**F1** mở hướng dẫn Việt/Anh (cuộn bằng ↑↓, PageUp/PageDown, Home/End, kể cả ở
30×9). **F2** mở danh sách thao tác: gõ để lọc, mũi tên chọn, Enter chạy. Mỗi dòng
ghi phím tương ứng; thao tác đang bị khóa ghi kèm lý do (file chỉ đọc, AI đang
xử lý, thẻ xem trước, tác vụ nền).

## Chính sách xung đột phím

1. **Giữ phím đã có** của Guinea Note (Ctrl+L đến dòng, F6/F7/F8/F10…) để không
   phá thói quen hiện tại. Phím của chức năng thư mục đã gỡ (Ctrl+K, Ctrl+B,
   Ctrl+E, Ctrl+G, F4, F5) hiện không gán cho thao tác nào.
2. **Thao tác mới theo Notepad++** khi terminal truyền được: Ctrl+D nhân đôi,
   Ctrl+←/→ theo từ, Ctrl+Backspace/Delete xóa theo từ, Tab/Shift+Tab thụt khối,
   Ctrl+X/C không chọn = cả dòng. Di chuyển dòng dùng **Alt+↑/↓** (kiểu VS Code)
   vì Ctrl+Shift+↑/↓ của Notepad++ trùng phím cuộn của Windows Terminal.
3. **Mỗi thao tác có phím chính truyền được qua terminal**; tổ hợp dễ bị giữ chỉ là
   phím phụ. Mọi thao tác chạy được bằng tên trong F2.

## Thẻ và file

| Thao tác | Phím chính | Phím phụ |
| --- | --- | --- |
| Tạo thẻ | Ctrl+N | Ctrl+T |
| Mở file / thư mục | Ctrl+O | |
| Lưu / lưu thành | Ctrl+S / **Alt+S** | Ctrl+Shift+S |
| Đóng thẻ / thoát | Ctrl+W / Ctrl+Q | |
| Đóng nhiều thẻ: menu của thẻ | **Alt+Shift+W** | Nhấp phải vào thẻ; F2 `close-others`, `close-left`, `close-right`, `close-saved`, `close-all` |
| Quản lý toàn bộ thẻ | **F12** | Ctrl+P |
| Thẻ trước / sau | **F6 / F7** | Shift+F6; Alt+← / Alt+→; Ctrl+PageUp / Ctrl+PageDown; Ctrl+Shift+Tab / Ctrl+Tab |
| Đến thẻ 1–8 / thẻ cuối | **Alt+1 … Alt+8 / Alt+9** | F2 `tab-1` … `tab-8`, `tab-last` |

Ở thẻ cuối, F7 giữ nguyên thẻ (ở thẻ đầu, F6 cũng vậy); bật **Chuyển thẻ vòng
tròn** trong F9 Thiết lập (`tab_wrap = true`) để đi vòng từ thẻ cuối về thẻ đầu.
Mặc định tắt.

**Đóng nhiều thẻ** (Alt+Shift+W, hoặc nhấp phải vào một thẻ trên thanh thẻ hay
trong danh sách F12): `1` thẻ này, `2` các thẻ khác, `3` các thẻ bên trái, `4`
các thẻ bên phải, `5` các thẻ đã lưu, `6` tất cả. Mỗi dòng ghi số thẻ sẽ đóng và
bao nhiêu thẻ chưa lưu. Nếu có thẻ chưa lưu (kể cả câu trả lời AI đang chạy),
Guinea Note hỏi trước khi đóng bất kỳ thẻ nào và nêu tên các thẻ đó: **S** lưu rồi
đóng hết (khi mọi thẻ chưa lưu đều có file), **K** giữ lại các thẻ chưa lưu, chỉ
đóng thẻ đã lưu, **D** không lưu, **Esc** hủy. Lưu lỗi thì không đóng thẻ nào.
Thẻ Agent đang xử lý luôn được giữ lại. Gán phím riêng cho từng lệnh bằng F2
`edit-keybindings`.

Quản lý thẻ (Ctrl+P / F12) mở sẵn ở thẻ vừa dùng trước đó, nên Ctrl+P rồi Enter
quay lại thẻ đó. Trong danh sách: gõ để lọc, Ctrl+U xóa lọc; ↑↓ hoặc
Tab/Shift+Tab chọn; Enter chuyển, Ctrl+S lưu, Ctrl+W đóng, **Ctrl+D so sánh**
thẻ đã chọn với thẻ đang mở, Ctrl+N tạo; Esc/Ctrl+P/F12 đóng danh sách.

## Soạn thảo

| Thao tác | Phím chính | Phím phụ |
| --- | --- | --- |
| Hoàn tác / làm lại | Ctrl+Z / Ctrl+Y | Ctrl+Shift+Z |
| Chọn hết | Ctrl+A | |
| Sao chép / cắt / dán (không chọn: cả dòng) | Ctrl+C / Ctrl+X / Ctrl+V | |
| Từ trước / sau | Ctrl+← / Ctrl+→ | Alt+B / Alt+F |
| Chọn theo từ | Ctrl+Shift+← / Ctrl+Shift+→ | |
| Xóa từ phía trước / sau | Ctrl+Backspace / Ctrl+Delete | Alt+Backspace / Alt+D |
| Thụt / lùi lề (vùng chọn nhiều dòng) | Tab / Shift+Tab | |
| Nhân đôi dòng hoặc vùng chọn | Ctrl+D | |
| Bật/tắt comment dòng | **Ctrl+/** | F2 `toggle-comment` |
| Đến dấu ngoặc tương ứng (bấm lần nữa để quay lại) | **Alt+J** | F2 `goto-bracket` |
| Chọn đến dấu ngoặc tương ứng (gồm cả hai dấu) | **Alt+Shift+J** | F2 `select-to-bracket` |
| Đưa dòng lên / xuống | Alt+↑ / Alt+↓ | |
| Đầu mã của dòng (sau thụt lề), bấm lần nữa về đầu dòng | Home | Shift+Home chọn tới đó |
| Bỏ vùng chọn, giữ con trỏ | Esc | |
| Đổi phím tắt (keybindings.toml, lưu là áp dụng) | F2 `edit-keybindings` | `"lệnh" = "Alt+O"`; phím bạn đặt thắng phím mặc định |
| Đổi màu giao diện Tùy chỉnh (theme.toml, lưu là áp dụng) | F2 `edit-theme` | F9 › Chủ đề màu › Tùy chỉnh |
| Chia đôi màn hình: thẻ này và thẻ dùng trước đó cạnh nhau (lần nữa để đóng) | **Ctrl+\\** | F2 `split-editor` |
| Sang nửa màn hình bên kia | **Alt+W** | Nhấp vào bên kia; F2 `focus-other-pane` |
| Đi tới tiêu đề hoặc mục trong file Markdown, TOML, INI, YAML, SQL (gõ để lọc, Enter đi tới) | **Ctrl+R** | F2 `go-to-section`; F2 `next-section` / `prev-section` |
| Định dạng JSON hoặc SQL (vùng chọn hoặc cả file) | **Alt+Shift+F** | F2 `format-document`; F2 `minify-json` gộp JSON thành một dòng |
| Chép prompt AI hoàn chỉnh (hỏi biến còn trống trước) | **Alt+Shift+C** | F2 `copy-prompt`; prompt mới: F2 `new-prompt` ([PROMPTS.md](PROMPTS.md)) |
| Gửi prompt (hoặc thao tác nhanh trên vùng chọn) tới AI local; bấm lại để hủy | **Alt+Shift+R** | F2 `ai-run`; Esc trong tab trả lời cũng hủy ([LOCAL_AI.md](LOCAL_AI.md)) |
| Chọn ngữ cảnh AI cho prompt, ở tab prompt hoặc tab trả lời (Enter chạy, Space chỉ chọn) | **Alt+Shift+X** | F2 `ai-run-with`; ghi vào dòng `context:` của prompt |
| Qua lại giữa prompt và câu trả lời AI của nó | **Alt+Shift+G** | F2 `ai-link`; hoặc nhấp liên kết trên viền trên |
| Thay đoạn thao tác nhanh đã đọc (vùng chọn hoặc cả file) bằng câu trả lời AI, một bước Hoàn tác | **Alt+Shift+A** | F2 `ai-apply`; chỉ khi đoạn gốc chưa đổi từ lúc gửi ([LOCAL_AI.md](LOCAL_AI.md)) |
| Điền các `{{biến}}` của prompt | **Alt+Shift+V** | F2 `prompt-variables` |
| Chèn nội dung (hoặc vùng chọn) của tab khác vào prompt | **Alt+Shift+I** | F2 `prompt-insert` |
| Tự đóng ngoặc: `(` `[` `{` (và dấu nháy trong code) thêm dấu đóng; gõ dấu đóng để đi qua; Backspace xóa cặp rỗng; gõ khi có vùng chọn thì bọc vùng chọn | Tự động | Tắt ở F9 › Tự đóng ngoặc |
| Chọn một từ / cả dòng (kèm xuống dòng) | Nhấp đúp / nhấp ba lần | Shift+nhấp mở rộng vùng chọn |
| Đầu / cuối tài liệu | Ctrl+Home / Ctrl+End | |
| Đến dòng[:cột grapheme], 1-based | Ctrl+L | Ctrl+G (như Notepad++) |
| Bật/tắt bookmark dòng hiện tại | **Ctrl+F2** | Nhấp vào số dòng |
| Bookmark sau / trước | **Alt+F2** / **Shift+F2** | F2 `bookmark-next` / `bookmark-prev` |
| Chỗ sửa sau / trước (lề lịch sử thay đổi) | F2 `change-next` / `change-prev` | Quay vòng như bookmark |
| Gợi ý từ trong các thẻ đang mở | **Ctrl+Space** | F2 `complete-word` |
| So sánh thẻ này với thẻ trước đó | F2 `compare-tabs` | Trong thẻ so sánh: `n` / `p`, Enter mở dòng |

**Lề lịch sử thay đổi** (như Change History của Notepad++): trong lề số dòng,
`▌` màu cam là dòng khác với file trên đĩa (lần lưu tới sẽ ghi), `┃` màu xanh là
dòng đã sửa từ lúc mở và đã lưu. Undo về đúng nội dung lúc mở hoặc lúc lưu thì
dấu biến mất. Tắt bằng `change_history = false` trong config.

**Gợi ý từ** (Ctrl+Space): danh sách hiện cạnh con trỏ, gồm các từ trong mọi
thẻ đang mở bắt đầu bằng từ đang gõ. Gõ tiếp để lọc, ↑/↓ để chọn, Enter hoặc
Tab để chèn (một bước Undo), Esc để đóng. Từ tiếng Việt dựng sẵn (NFC) hay tổ
hợp (NFD) đều khớp.

**So sánh hai thẻ** (F2 `compare-tabs`): so thẻ đang mở với thẻ dùng trước
đó, hiện kết quả trong một thẻ chỉ đọc. Dòng bị xóa màu đỏ, dòng thêm màu
xanh, phần khác trong dòng được tô nổi. `n` / `p` (hoặc F2 `compare-next` /
`compare-prev`) chuyển giữa các chỗ khác; Enter mở dòng đó trong thẻ của nó;
`r` so sánh lại với nội dung hiện tại (khi một trong hai thẻ đã sửa, `n` / `p`
nhắc điều này); Esc hủy khi đang so sánh. Muốn so với thẻ khác, mở Ctrl+P,
chọn thẻ đó rồi bấm Ctrl+D (hoặc nút So sánh).

Công cụ dòng/chữ kiểu Notepad++ chạy từ **F2** (không gán phím để tránh xung
đột): `sort-lines`, `sort-lines-desc`, `remove-duplicate-lines`,
`remove-empty-lines`, `trim-trailing`, `reverse-lines`, `join-lines`,
`tabs-to-spaces`, `leading-spaces-to-tabs`, `upper-case`, `lower-case`,
`title-case`, `toggle-comment` (cũng là Ctrl+/); kiểu xuống dòng: `eol-lf`, `eol-crlf`; bookmark: `bookmark-copy`, `bookmark-remove-lines`,
`bookmark-clear`. Notepad++ dùng F2 cho bookmark sau, nhưng F2 của Guinea Note là
danh sách thao tác nên bookmark sau là Alt+F2. Thao tác dòng áp dụng cho các dòng đã chọn, hoặc cả file khi
không chọn nhiều dòng; đổi hoa thường áp dụng cho vùng chọn hoặc dòng hiện tại.
`join-lines` nối các dòng đã chọn, hoặc dòng hiện tại với dòng sau (Ctrl+J không
gán được vì terminal gửi nó như LF). `eol-lf` / `eol-crlf` đổi mọi xuống dòng
của cả file trong một bước hoàn tác. `encoding` (hoặc bấm vào tên mã hóa ở thanh
trạng thái) mở hộp thoại Mã hóa: ↑↓ chọn mã hóa, Tab/R/S chọn Mở lại bằng hoặc
Lưu bằng, Enter áp dụng.

Nhiều con trỏ và chọn khối: **Alt+Shift+mũi tên** chọn khối (theo ô hiển thị,
như chế độ cột của Notepad++), **Alt+kéo chuột** cũng vậy, **Alt+click** thêm hoặc
bỏ một con trỏ, **Alt+N** chọn thêm chỗ trùng kế tiếp, **Alt+Shift+N** chọn mọi chỗ
trùng, **Ctrl+Alt+Up / Ctrl+Alt+Down** thêm con trỏ ở dòng trên / dưới. Gõ, xóa,
Enter, Tab và dán tác động ở mọi con trỏ (dán số dòng bằng số con trỏ thì mỗi con
trỏ một dòng); mũi tên, Home, End, Ctrl+mũi tên di chuyển tất cả; Ctrl+C nối các
vùng chọn; Ctrl+Z hoàn tác một lượt gõ trong một bước; **Esc** trở về một con trỏ.

Mark kiểu Notepad++ (Search › Mark All) cũng chạy từ **F2** (Ctrl+M trùng Enter
trong terminal): `mark-all` tô mọi chỗ trùng với vùng chọn (một dòng), từ tại con
trỏ, hoặc nội dung ô tìm của Ctrl+F, theo tùy chọn Alt+C/Alt+W đang bật;
`mark-bookmark` đặt bookmark cho mọi dòng có đánh dấu (chạy nền, tối đa 100.000
dòng) để dùng tiếp `bookmark-copy` / `bookmark-remove-lines`; `mark-clear` xóa đánh dấu.

Enter giữ thụt lề của dòng hiện tại (không áp dụng khi đang dán). Gõ liên tục là
một bước hoàn tác cho tới khi dừng khoảng 1 giây, di chuyển con trỏ, lưu hoặc dùng
lệnh khác. Chi tiết: [hành vi editor](EDITOR_BEHAVIOR.md).

## Một bảng Find/Replace

**Ctrl+F và Ctrl+H mở cùng một bảng**, luôn có ô tìm và ô thay. Trong bảng:

| Thao tác | Phím |
| --- | --- |
| Tới ô tìm / ô thay và chọn nội dung ô | Ctrl+F / Ctrl+H |
| Qua ô nhập, kết quả và các nút | **Tab / Shift+Tab** |
| Kích hoạt nút đang focus | **Enter / Space** |
| Kết quả sau / trước | F3 / Shift+F3; Enter / Shift+Enter ở ô nhập; ↓ / ↑ |
| Về vị trí kết quả trong editor | Enter ở danh sách hoặc nút Go |
| Thay một / tất cả | **Ctrl+R / Alt+A** (Ctrl+Shift+R nếu terminal phân biệt được) |
| Phân biệt hoa thường / khớp cả từ | **Alt+C / Alt+W** (bật/tắt; mặc định phân biệt hoa thường, không khớp cả từ) |
| Chọn hết / xóa ô | Ctrl+A / Ctrl+U |
| Đóng, hủy công việc chưa áp dụng | Esc |

Trong lúc công cụ dòng/chữ/comment lớn (> 1 triệu ký tự) đang chạy nền, **Esc**
hủy nó: văn bản và lịch sử Undo không đổi. Phím gõ trong lúc mở file hoặc chạy
công cụ được giữ lại và áp dụng đúng thứ tự khi xong. Ctrl+Q/Ctrl+W (hoặc nút
Đóng) bấm trong lúc đang lưu sẽ chờ lưu xong rồi mới thoát/đóng (vẫn hỏi nếu
còn thay đổi chưa lưu; lưu lỗi thì không đóng gì); Esc hủy việc chờ đó.

Thứ tự Tab: **Tìm → Thay bằng → Kết quả → Trước → Sau → Go → Thay → Tất cả**.
Ctrl+F rồi Tab cũng tới ô thay nếu terminal không truyền đúng Ctrl+H.

## Tìm trong nhiều file

**Ctrl+F3** (Ctrl+Shift+F nếu terminal phân biệt được; F2 `find-in-files`) mở
bảng có ô **Tìm**, **Trong thư mục** (mặc định là thư mục của file đang mở) và
**File** (bộ lọc như `*.rs *.md`, `!target` để loại file/thư mục; để trống là
mọi file).

| Thao tác | Phím |
| --- | --- |
| Qua các ô và nút Tìm tất cả | Tab / Shift+Tab, ↓ / ↑ |
| Tìm | **Enter** ở bất kỳ ô nào |
| Phân biệt hoa thường / khớp cả từ / regex | Alt+C / Alt+W / Alt+R |
| Xóa ô | Ctrl+U |
| Hủy lượt tìm đang chạy (giữ kết quả đã có) | **Esc** |
| Mở kết quả ở dòng con trỏ trong thẻ kết quả | **Enter** |
| Kết quả sau / trước (mở luôn) | F2 `result-next` / `result-prev` |

Kết quả nằm trong một thẻ chỉ đọc, nhóm theo file, dùng lại cho mọi lượt tìm.
File đang mở được tìm theo nội dung đang sửa (cả phần chưa lưu). Bỏ qua mục ẩn
(tên bắt đầu bằng `.`), link, file nhị phân, file không phải UTF-8, file trên
16 MiB và tên file chứa thông tin bí mật (`.env`, `*.pem`, `id_rsa`…); số file bị
bỏ qua được ghi ở đầu thẻ. Tối đa 10.000 dòng kết quả và 50.000 file. Không tìm
trong thư mục mạng (UNC).

## Không gian làm việc và xem

| Thao tác | Phím chính | Phím phụ |
| --- | --- | --- |
| Hướng dẫn / danh sách thao tác | F1 / F2 | |
| Tìm kết quả tiếp theo | F3 | |
| Chọn bố cục xem trước | F8 | |
| Tab trả lời AI: đổi giữa xem và thô ngay trên tab | F8 | nút `Xem  Thô` trên viền |
| Đóng chế độ xem song song / xem trước (về nguồn) | **Shift+F8** | **Alt+F8** (hoặc nút `× Close`) |
| Thiết lập (chủ đề màu, xuống dòng, lề thay đổi, ngôn ngữ) / Thông tin file | F9 / F10 | ↑↓ chọn dòng, ← → / Space đổi, 1–4 nhảy tới dòng, D mặc định, Enter áp dụng |
| Kiểm tra bản mới và cập nhật (`check-update`) | F2 | F9 › Thông tin › **U**, hoặc bấm vào số phiên bản ở thanh trên |
| Chế độ tập trung | F11 | **Shift+F11** |
| Mục lục Markdown | Alt+M | |
| Bật/tắt tự xuống dòng (`word-wrap`) | Alt+Z | F2 |
| Cuộn khung nhìn lên / xuống một hàng, con trỏ giữ nguyên | Ctrl+↑ / Ctrl+↓ | Lăn chuột: 3 hàng mỗi nấc, lăn nhanh liên tục tăng lên 6 rồi 9 hàng; Alt+lăn chuột cuộn một trang |
| Cuộn khung nhìn sang trái / phải nửa màn hình | Alt+PageUp / Alt+PageDown | Shift+lăn chuột |
| Xem trước: trang sau / trang trước | Space / Shift+Space | PageDown / PageUp |
| Xem trước: nửa trang xuống / lên · đầu / cuối | d / u · g / G | Home / End |
| Xem trước: tiêu đề sau / trước (theo mục lục) | ] / [ | n / p |
| Lăn chuột trên mục lục | chọn mục mà không nhảy; Enter hoặc nhấp để nhảy | |

Enter trong trình soạn thảo: giữ thụt lề như cũ; trong Markdown và văn bản
thường, dòng danh sách (`-`, `*`, `+`, `1.`, `1)`, `- [ ]`) tự tiếp tục với ký
hiệu kế tiếp (số tự tăng, ô việc mới chưa đánh dấu) và Enter trên mục rỗng kết
thúc danh sách; trong mã nguồn, dòng kết thúc bằng `{`, `(`, `[` (và `:` trong
Python/YAML) thụt thêm một mức, Enter giữa cặp ngoặc đưa ngoặc đóng xuống dòng
riêng. Nội dung dán vào không bị thay đổi. Ctrl+Z lần đầu bỏ bước tự động này.

## Bảng dữ liệu (review CSV/TSV, dữ liệu thô, `v` trong JSON/XML/YAML/TOML)

| Thao tác | Phím |
| --- | --- |
| Di chuyển ô | ↑ ↓ ← → (hoặc j / k) |
| Trang trước / sau · dòng đầu / cuối | PageUp / PageDown · Home / End (Ctrl+Home / Ctrl+End) |
| Cột đầu / cột cuối | Ctrl+Left / Ctrl+Right |
| Sắp xếp theo cột đang chọn: tăng → giảm → bỏ | s (hoặc bấm vào tiêu đề cột) |
| Lọc dòng: `chữ`, `cột:chữ`, `cột=giá trị`, `cột!=giá trị`, `cột>10`, `cột<=5` | / (hoặc f) · Esc xóa lọc |
| Bảng bản ghi: cả dòng + thống kê cột | Enter (Esc đóng) |
| Chép ô · chép cả dòng (phân cách Tab) | c · C |
| Gửi các dòng đang hiện (đã lọc, sắp xếp) vào prompt: Markdown, CSV hoặc JSON | p (←→ đổi dạng, ↑↓ chọn nơi gửi, Enter) |
| Dòng đầu là tiêu đề / là dữ liệu | h |
| Đổi kiểu xem: bảng ↔ thẻ bản ghi (JSON/XML: định dạng → cây → bảng) | v |
| Danh sách cột (nhảy tới cột) | Alt+M rồi Tab |
| Xem văn bản bất kỳ dạng bảng (log, báo cáo, file xuất) | F2 `review-table` |

Bảng tự nhận dấu phân cách (`,` `;` Tab `|`, cột căn bằng khoảng trắng) và
dòng tiêu đề; file `;` đọc số thập phân dấu phẩy (`9,5`). Bảng chỉ để xem:
nguồn không bao giờ bị sửa.

## File rất lớn (xem chỉ đọc)

Mở file vượt ngưỡng cảnh báo (mặc định 10 MiB) sẽ hỏi: **V Xem chỉ đọc**
(chọn sẵn), **Y Vẫn mở** (nạp cả file để sửa) hoặc **Hủy**. Xem chỉ đọc
không nạp file vào bộ nhớ: chỉ các dòng trên màn hình được đọc từ đĩa, chỉ mục
dòng dựng ở luồng nền (thanh trạng thái hiện phần trăm) và vẫn cuộn được ngay.

| Thao tác | Phím |
| --- | --- |
| Dòng trước / sau · trang · đầu / cuối file | ↑ ↓ · PageUp / PageDown · Ctrl+Home / Ctrl+End |
| Cuộn ngang | ← → (Ctrl: nhanh hơn) · Home về đầu dòng · End tới cuối dòng |
| Tìm trong cả file (chữ thường thì không phân biệt hoa thường A–Z) | Ctrl+F · F3 / n tiếp · Shift+F3 / N trước · Esc dừng |
| Tới dòng | Ctrl+G |
| Chọn một đoạn dòng · chép | Shift+↑↓ / Shift+PageUp/PageDown / Shift+nhấp chuột · Ctrl+C |

Mỗi dòng hiện tối đa 64 KiB (phần cắt có dấu …); một lần chép tối đa 32 MiB.

Tự xuống dòng được ghi nhớ giữa các lần chạy (`view.toml` cạnh
`preferences.toml`) hoặc đặt bằng `wrap` trong file cấu hình.
Khi tự xuống dòng, ↑/↓ và PageUp/PageDown đi theo **hàng trên màn hình** và giữ
cột mục tiêu; không có cuộn ngang. Thanh cuộn nằm trên viền khung soạn thảo:
nhấp hoặc kéo để cuộn. Khi tắt tự xuống dòng, giữ chuột ở mép trái hoặc phải
trong lúc kéo chọn để cuộn và mở rộng vùng chọn.

Chọn file (Ctrl+O):
↑↓/Page chọn, Enter mở, Tab điền, Alt+Up thư mục cha, Ctrl+U xóa, Esc hủy.
**Ctrl+R** chuyển giữa thư mục và 20 file mở/lưu gần đây (F2 `open-recent` mở
thẳng danh sách này); file không còn tồn tại hiện mờ với dấu ×, **Delete** bỏ
mục đang chọn khỏi danh sách. Xem
trước: mũi tên/Page/Home/End cuộn, Esc về nguồn.

Hộp xác nhận: đóng thẻ chưa lưu có **Lưu** (được chọn sẵn; thẻ chưa đặt tên là
**Lưu thành…** rồi tự đóng sau khi lưu), **Không lưu**, **Hủy**; thoát có **Lưu
hết & thoát** (chỉ khi mọi thẻ chưa lưu đều đã có tên file), **Bỏ & thoát**,
**Hủy**; tải lại chọn sẵn **Hủy**, file lớn chọn sẵn **Xem chỉ đọc**. Tab/←→
chọn, Enter/Space thực hiện, **S** lưu, **V** xem chỉ đọc, **Y** hoặc **D** thực
hiện (bỏ, tải lại, mở), **N**/Esc hủy.

## Khi terminal giữ phím

Bảng dưới ghi các phím mặc định của terminal phổ biến có thể không tới được
Guinea Note, và cách thay thế. Đây là **phân tích theo cấu hình mặc định** của
từng terminal và cách mã hóa phím của crossterm; kiểm chứng runtime hiện chỉ chạy
trên Windows ConPTY (không qua Windows Terminal), nên chưa xác nhận từng dòng
trên từng terminal.

| Phím | Bị giữ hoặc đổi nghĩa ở | Dùng thay |
| --- | --- | --- |
| F11 | Windows Terminal, GNOME Terminal: toàn màn hình; macOS: Show Desktop | **Shift+F11**, F2 `focus-mode` |
| F10, F1 | GNOME Terminal: mở menu, Help | F2 `file-info`, F2 `help` |
| Alt+F2 | GNOME/KDE: hộp Run của desktop | F2 `bookmark-next` |
| Ctrl+Tab / Ctrl+Shift+Tab | Windows Terminal và terminal có thẻ: đổi thẻ terminal | F6 / F7, Alt+← / Alt+→ |
| Ctrl+PageUp / Ctrl+PageDown | GNOME Terminal, Konsole: đổi thẻ terminal | F6 / F7 |
| Alt+← → ↑ ↓ | Windows Terminal khi có nhiều pane (chuyển pane); macOS Terminal gửi Option+←/→ thành Alt+B/F | F6 / F7; F2 `move-line-up/down`; Alt+B/F vẫn là di chuyển theo từ |
| Ctrl+Shift+chữ (S, Z, R) | Mã hóa terminal cũ không phân biệt với Ctrl+chữ; Windows Terminal dành Ctrl+Shift+T/W/P/F/C/V | Alt+S, Ctrl+Y, Alt+A |
| Ctrl+Shift+↑ / ↓ | Windows Terminal: cuộn | Alt+↑ / Alt+↓ |
| Ctrl+↑ / Ctrl+↓ | conhost cũ (không ở chế độ VT): cuộn bộ đệm console | Lăn chuột, F2 `scroll-up` / `scroll-down` |
| Alt+PageUp / Alt+PageDown | Terminal không gửi bộ biến đổi cho PageUp/PageDown | Shift+lăn chuột, thanh cuộn, F2 `scroll-left` / `scroll-right` |
| Ctrl+A | GNU screen dùng làm prefix | F2 `select-all` |
| Ctrl+Backspace | Nhiều terminal Unix gửi `^H`, crossterm đọc thành Ctrl+H (mở Thay thế) | **Alt+Backspace** |
| Ctrl+C | Windows Terminal: sao chép khi đang có vùng chọn của terminal | F2 `copy` |
| Ctrl+V | Windows Terminal: tự dán (vẫn vào editor như một lần dán) | — |
| Ctrl+P | Terminal tích hợp của VS Code có thể giữ cho lệnh của VS Code | F12, F2 |
| Ctrl+M, Ctrl+I, Ctrl+[, Ctrl+J | Là Enter, Tab, Esc, LF | Không gán cho thao tác nào |

Ctrl+S, Ctrl+Q, Ctrl+Z và Ctrl+Y không bị hiểu thành XON/XOFF/tạm dừng vì Guinea
Note bật raw mode. Trên Windows, adapter đọc mã phím ảo nên phân biệt được
Ctrl+Backspace với Ctrl+H và Ctrl+Shift+chữ với Ctrl+chữ.

## Đồng bộ phím và chuột

Mọi nhãn phím trên header, thanh công cụ thẻ, chân trang và màn hình chào được
sinh từ bảng phím (`commands::short_key`, `commands::hints`), không viết tay.
Test kiểm tra: mọi vùng bấm của cửa sổ chính chạy một lệnh hợp lệ và mọi nút
trong hộp thoại có bộ xử lý chuột (5 kích thước × 2 ngôn ngữ × chào/soạn
thảo/tập trung, mỗi hộp thoại); hướng dẫn F1 và chuỗi giao diện chỉ nhắc phím có
trong bảng phím hoặc phím ngữ cảnh của hộp thoại.

Ảnh bảng phím v1 (EN/VI, 30×9): [docs/diagnostics/keymap-v1](diagnostics/keymap-v1/manifest.json).
Ảnh trong `diagnostics/keyboard/` là bằng chứng lịch sử trước khi đổi F7/F8/F10.

Kiểm chứng Windows/ConPTY với `mouse = false`: `python -X utf8 scripts/pty_keyboard.py`.
Probe này cũng đạt trên Linux x86_64 (container Debian 12, PTY của Python). Xung
đột phím của từng terminal emulator Linux/macOS và SSH chưa được kiểm chứng
runtime.
