//! Only interface strings are translated. Document text and paths never pass
//! through this catalog. Command names remain stable in both locales.
use serde::Deserialize;
use std::borrow::Cow;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    Vi,
    #[default]
    En,
}

impl Locale {
    pub fn ai_action(self, action: &str) -> Cow<'static, str> {
        self.tr(match action {
            "read" => "Reading",
            "search" => "Searching",
            "analyze" => "Analyzing",
            "plan patch" => "Planning changes",
            "apply patch" => "Applying changes",
            "save" => "Saving",
            "review" => "Opening review",
            _ => "Working",
        })
    }
    pub fn toggle(self) -> Self {
        if self == Self::Vi { Self::En } else { Self::Vi }
    }
    pub fn tr<'a>(self, text: &'a str) -> Cow<'a, str> {
        if self == Self::En {
            return Cow::Borrowed(text);
        }
        let translated = match text {
            "Go to line[:column] (1-based)" => "Đến dòng[:cột] (bắt đầu từ 1)",
            "Invalid line or column" => "Dòng hoặc cột không hợp lệ",
            "Indexing long line… keep typing or moving" => {
                "Đang lập chỉ mục dòng dài… vẫn có thể gõ hoặc di chuyển"
            }
            "Indexing long line… click again when it finishes" => {
                "Đang lập chỉ mục dòng dài… hãy nhấp lại khi hoàn tất"
            }
            "No section below" => "Không còn mục phía dưới",
            "Split closed" => "Đã đóng chia đôi màn hình",
            "No settings folder; set APPDATA, XDG_CONFIG_HOME or HOME" => {
                "Không có thư mục thiết lập; hãy đặt APPDATA, XDG_CONFIG_HOME hoặc HOME"
            }
            "Open a second tab to split the editor" => "Mở thêm một thẻ để chia đôi màn hình",
            "Split · Alt+W other side · split-editor again closes" => {
                "Chia đôi · Alt+W sang bên kia · split-editor lần nữa để đóng"
            }
            "The editor is not split; F2 split-editor splits it" => {
                "Màn hình chưa chia đôi; F2 split-editor để chia"
            }
            "No section above" => "Không còn mục phía trên",
            "Recovered drafts opened; use Save As to keep them" => {
                "Đã mở bản nháp khôi phục; dùng Lưu thành để giữ lại"
            }
            "Recovery warning" => "Cảnh báo khôi phục bản nháp",
            "Older Undo steps trimmed to keep history within its budget" => {
                "Đã bỏ các bước Hoàn tác cũ vượt giới hạn lịch sử"
            }
            "… Review limited to 100,000 rows or 16 MiB of display budget; source is complete." => {
                "… Xem trước giới hạn 100.000 dòng hoặc 16 MiB ngân sách hiển thị; nguồn vẫn đầy đủ."
            }

            "Word wrap on: long lines continue on the next row" => {
                "Đã bật tự xuống dòng: dòng dài tiếp tục ở hàng dưới"
            }
            "Word wrap off: long lines scroll sideways" => {
                "Đã tắt tự xuống dòng: dòng dài cuộn ngang"
            }
            "Word wrap is on: every row fits, nothing to scroll sideways" => {
                "Đang bật tự xuống dòng: mọi hàng vừa khung, không cần cuộn ngang"
            }
            "Wrap" => "Xuống dòng",
            "EDITOR" => "SOẠN THẢO",
            "AI PROMPT" => "PROMPT AI",
            "LARGE FILE" => "FILE LỚN",
            "READ ONLY" => "CHỈ ĐỌC",
            "START HERE" => "BẮT ĐẦU",
            "SOURCE" => "NGUỒN",
            "SPLIT" => "SONG SONG",
            "REVIEW" => "XEM TRƯỚC",
            "Reading" => "Đang đọc",
            "Searching" => "Đang tìm",
            "Analyzing" => "Đang phân tích",
            "Planning changes" => "Lập thay đổi",
            "Applying changes" => "Áp dụng thay đổi",
            "Saving" => "Đang lưu",
            "Opening review" => "Đang mở xem trước",
            "Working" => "Đang xử lý",
            "AI released this tab; original access restored" => {
                "AI đã trả quyền thẻ; khôi phục trạng thái truy cập ban đầu"
            }
            "REVIEW · F8" => "XEM TRƯỚC · F8",
            "Welcome" => "Chào bạn",
            "Untitled" => "Chưa đặt tên",
            " AI · READ ONLY " => " AI · CHỈ ĐỌC ",
            "AI is working in this tab; read-only until it finishes" => {
                "AI đang thao tác thẻ này; chỉ đọc cho đến khi hoàn tất"
            }
            "Tabs" => "Thẻ",
            "Replacing" => "Đang thay thế",
            "Sorting lines" => "Đang sắp xếp dòng",
            "Updating lines" => "Đang cập nhật dòng",
            "Changing case" => "Đang đổi hoa/thường",
            "Converting line endings" => "Đang chuyển kiểu xuống dòng",
            "Done" => "Xong",
            "Indexing the long line… the caret follows" => {
                "Đang lập chỉ mục dòng dài… con trỏ sẽ di chuyển sau"
            }
            "Finding" => "Đang tìm",
            "Open file" => "Mở file",
            "Open" => "Mở",
            "Find/Replace" => "Tìm/Thay",
            "Find" => "Tìm",
            "Review" => "Xem trước",
            "Close split" => "Đóng chia đôi",
            "View" => "Xem",
            "Settings" => "Thiết lập",
            "Info" => "Chi tiết",
            "New" => "Mới",
            "Save" => "Lưu",
            "Close" => "Đóng",
            "All" => "Tất cả thẻ",
            "Help" => "Trợ giúp",
            "Commands" => "Lệnh",
            "Exit focus" => "Thoát tập trung",
            "Navigate" => "Di chuyển",
            "Copy" => "Sao chép",
            "Prev" => "Trước",
            "Next" => "Sau",
            "New tab" => "Thẻ mới",
            "Quit" => "Thoát",
            "Keyboard guide" => "Hướng dẫn phím",
            "Nothing to change" => "Không có gì để thay đổi",
            "Moved to line" => "Đã đến dòng",
            "No bookmarks" => "Chưa có bookmark",
            "Last tab · F9 Settings can wrap to the first" => {
                "Đây là thẻ cuối · bật chuyển vòng trong F9 Thiết lập"
            }
            "First tab · F9 Settings can wrap to the last" => {
                "Đây là thẻ đầu · bật chuyển vòng trong F9 Thiết lập"
            }
            "No matching bracket at the cursor" => "Không có dấu ngoặc tương ứng tại con trỏ",
            "Searching files… Esc cancels" => "Đang tìm trong các file… Esc hủy",
            "Cancelling Find in Files…" => "Đang hủy tìm trong nhiều file…",
            "Find in Files failed" => "Tìm trong nhiều file bị lỗi",
            "A Find in Files search is running; Esc cancels it" => {
                "Đang có một lượt tìm trong nhiều file; Esc để hủy"
            }
            "Type the folder to search" => "Nhập thư mục cần tìm",
            "Type the text to find" => "Nhập nội dung cần tìm",
            "Network folders are not searched" => "Không tìm trong thư mục mạng",
            "Folder not found" => "Không tìm thấy thư mục",
            "Move to a result line, then press Enter" => {
                "Đưa con trỏ tới một dòng kết quả rồi nhấn Enter"
            }
            "No Find in Files results" => "Chưa có kết quả tìm trong nhiều file",
            "Last result" => "Đã tới kết quả cuối",
            "First result" => "Đã tới kết quả đầu",
            "The file changed since the search; moved to the line" => {
                "File đã đổi từ lúc tìm; đã chuyển tới dòng đó"
            }
            "No changes since the file was opened" => "Chưa có chỗ sửa nào từ lúc mở file",
            "Type the start of a word, then Ctrl+Space" => "Gõ phần đầu của từ rồi bấm Ctrl+Space",
            "Word completion failed" => "Không gợi ý được từ",
            "The text changed; word completion closed" => "Văn bản đã đổi; đã đóng gợi ý từ",
            "Collecting words…" => "Đang gom từ…",
            "Compare is already running; Esc cancels" => "Đang so sánh; Esc để hủy",
            "Switch to a file tab to compare it" => "Hãy chuyển sang một thẻ file để so sánh",
            "Open a second tab to compare with" => "Hãy mở thêm một thẻ để so sánh",
            "Choose another file tab to compare with" => "Hãy chọn một thẻ file khác để so sánh",
            "Press r to compare again with the current text" => {
                "Nhấn r để so sánh lại với nội dung hiện tại"
            }
            "The compared tabs are closed" => "Các thẻ đã so sánh đã bị đóng",
            "Too large to compare (32 MiB per tab at most)" => {
                "Quá lớn để so sánh (tối đa 32 MiB mỗi thẻ)"
            }
            "Comparing… Esc cancels" => "Đang so sánh… Esc để hủy",
            "Compare cancelled" => "Đã hủy so sánh",
            "Compare failed" => "So sánh thất bại",
            "Move to a changed or unchanged line, then press Enter" => {
                "Hãy chuyển tới một dòng khác hoặc dòng giữ nguyên rồi bấm Enter"
            }
            "The compared tab was closed" => "Thẻ được so sánh đã đóng",
            "This tab changed since the compare; lines may have moved" => {
                "Thẻ này đã đổi sau khi so sánh; dòng có thể đã dịch chuyển"
            }
            "Run F2 compare-tabs first, then move in the compare tab" => {
                "Hãy chạy F2 compare-tabs trước, rồi di chuyển trong thẻ so sánh"
            }
            "The tabs are identical" => "Hai thẻ giống nhau",
            "Change history is off (change_history = false)" => {
                "Lề lịch sử thay đổi đang tắt (change_history = false)"
            }
            "Bookmark set" => "Đã đặt bookmark",
            "Bookmark removed" => "Đã bỏ bookmark",
            "Bookmarks cleared" => "Đã xóa mọi bookmark",
            "Bookmarking marked lines" => "Đang đặt bookmark cho dòng có đánh dấu",
            "Nothing to mark: select text, put the caret on a word or set a Find query" => {
                "Không có gì để đánh dấu: hãy chọn chữ, đặt con trỏ vào một từ hoặc nhập nội dung tìm"
            }
            "Marks cleared" => "Đã xóa đánh dấu",
            "No marks: use mark-all first" => "Chưa có đánh dấu: dùng mark-all trước",
            "This file type has no line comment" => "Loại file này không có comment dòng",
            "GUINEA NOTE\n\nCtrl+O  Open file\nCtrl+N  New document" => {
                "GUINEA NOTE\n\nCtrl+O  Mở file\nCtrl+N  Tài liệu mới"
            }
            "Ready — open a file to begin" => "Sẵn sàng — mở một file để bắt đầu",
            "unsaved" => "chưa lưu",
            " + New " => " + Mới ",
            " Save " => " Lưu ",
            " Close " => " Đóng ",
            "    A little more focused." => "    Tập trung từng ý tưởng.",
            "WORKSPACE" => "KHÔNG GIAN",
            "Settings saved" => "Đã lưu thiết lập",
            "Saving settings…" => "Đang lưu thiết lập…",
            "No AI answer is linked to this tab; Alt+Shift+R asks for one" => {
                "Tab này chưa có câu trả lời AI nào; Alt+Shift+R để hỏi"
            }
            "Turn Local AI on, choose a server and a model, then Enter" => {
                "Bật AI local, chọn server và model rồi bấm Enter"
            }
            "Local AI is off; turn it on in Settings" => "AI local đang tắt; bật trong Thiết lập",
            "The prompt is empty; write it first" => "Prompt đang trống; viết prompt trước",
            "Nothing to send: this tab is empty" => "Không có gì để gửi: tab này trống",
            "Type an instruction first" => "Gõ chỉ dẫn trước",
            "This file is over 256 KiB; select the part to send" => {
                "File này lớn hơn 256 KiB; chọn phần cần gửi"
            }
            "The selection is over 256 KiB; select less" => {
                "Vùng chọn lớn hơn 256 KiB; chọn ít hơn"
            }
            "The prompt is over 4 MiB; send less text" => {
                "Prompt lớn hơn 4 MiB; gửi ít nội dung hơn"
            }
            "Cancelling the AI answer…" => "Đang hủy câu trả lời AI…",
            "Asking the model for a short answer…" => "Đang hỏi model một câu ngắn…",
            "The local AI is still answering; Esc cancels" => {
                "AI local vẫn đang trả lời; Esc để hủy"
            }
            "Something is still running; update when it is done" => {
                "Còn việc đang chạy; cập nhật khi việc đó xong"
            }
            "Save or close the unsaved tabs first, then update" => {
                "Lưu hoặc đóng các thẻ chưa lưu trước, rồi cập nhật"
            }
            "No AI answer is running" => "Không có câu trả lời AI nào đang chạy",
            "Not an AI answer tab; Alt+Shift+R on a selection starts one" => {
                "Không phải tab câu trả lời AI; Alt+Shift+R trên vùng chọn để bắt đầu"
            }
            "This answer came from a prompt tab; there is no text to replace" => {
                "Câu trả lời này từ tab prompt; không có đoạn văn bản nào để thay"
            }
            "This answer has no text to replace any more; send it again" => {
                "Câu trả lời này không còn gắn với đoạn gốc; hãy gửi lại"
            }
            "The answer is empty" => "Câu trả lời trống",
            "The answer is not complete; send it again" => {
                "Câu trả lời chưa trọn; hãy gửi lại (Alt+Shift+R)"
            }
            "The tab this answer was made from is closed" => "Tab tạo ra câu trả lời này đã đóng",
            "The original text changed after it was sent; send it again" => {
                "Văn bản gốc đã đổi sau khi gửi; hãy gửi lại"
            }
            "The original tab is read-only now" => "Tab gốc đang ở chế độ chỉ đọc",
            "Replaced with the AI answer · Ctrl+Z undoes it" => {
                "Đã thay bằng câu trả lời AI · Ctrl+Z để hoàn tác"
            }
            "Settings saved; some take effect when Guinea Note opens again" => {
                "Đã lưu thiết lập; vài mục có hiệu lực khi mở lại Guinea Note"
            }
            "Saving settings… Esc cancels exit" => "Đang lưu thiết lập… Esc hủy thoát",
            "Settings applied for this session" => "Đã áp dụng thiết lập cho phiên này",
            "Review tab is read-only; return to source to edit or save" => {
                "Tab review chỉ đọc; về tab nguồn để chỉnh sửa hoặc lưu"
            }
            "Loading files…" => "Đang đọc danh sách file…",
            "Opening path…" => "Đang mở đường dẫn…",
            "Checking path…" => "Đang kiểm tra đường dẫn…",
            // The operating system's words for the usual read/write
            // failures (Linux, then Windows).
            "Permission denied (os error 13)" | "Access is denied. (os error 5)" => {
                "không có quyền truy cập (hệ điều hành từ chối)"
            }
            "No such file or directory (os error 2)"
            | "The system cannot find the file specified. (os error 2)" => {
                "không tìm thấy file hoặc thư mục"
            }
            "The system cannot find the path specified. (os error 3)" => "không tìm thấy thư mục",
            "No space left on device (os error 28)"
            | "There is not enough space on the disk. (os error 112)" => "ổ đĩa đã hết chỗ",
            "Read-only file system (os error 30)" => "ổ đĩa chỉ cho phép đọc",
            "The process cannot access the file because it is being used by another process. (os error 32)" => {
                "file đang bị chương trình khác dùng"
            }
            "Type a file name" => "Hãy gõ tên file",
            "Checking recent files…" => "Đang kiểm tra file gần đây…",
            "No recent files yet" => "Chưa có file gần đây",
            "Removed from recent files" => "Đã xóa khỏi danh sách file gần đây",
            "File no longer exists · Delete removes it from the list" => {
                "File không còn tồn tại · Delete để xóa khỏi danh sách"
            }
            "Search closed" => "Đã đóng tìm kiếm",
            "Input is limited to 4096 UTF-8 bytes" => "Ô nhập giới hạn 4096 byte UTF-8",
            "Document changed; search again before replacing" => {
                "Tài liệu đã thay đổi; tìm lại trước khi thay thế"
            }
            "Document is no longer active" => "Tài liệu không còn được chọn",
            "Search worker stopped; edit the query to retry" => {
                "Tìm kiếm bị dừng; sửa từ khóa để thử lại"
            }
            "Search cancelled" => "Đã hủy tìm kiếm",
            "Result exceeds 128 MiB; use a shorter replacement or replace one match" => {
                "Kết quả vượt 128 MiB; giảm nội dung thay thế hoặc thay từng mục"
            }
            "Welcome / your next idea starts here" => "Chào bạn / ý tưởng tiếp theo bắt đầu ở đây",
            " READ ONLY " => " CHỈ ĐỌC ",
            " EDIT " => " SOẠN ",
            " REVIEW " => " XEM ",
            "  ● MODIFIED" => "  ● ĐÃ SỬA",
            "  New buffer" => "  File mới",
            "  Comparison" => "  Kết quả so sánh",
            "  ● Saved" => "  ● Đã lưu",
            "KEYBOARD GUIDE" => "HƯỚNG DẪN PHÍM TẮT",
            "UNSAVED CHANGES / CONFIRM" => "THAY ĐỔI CHƯA LƯU / XÁC NHẬN",
            "COMMANDS" => "DANH SÁCH LỆNH",
            "OPEN / SEARCH / SAVE" => "MỞ / TÌM / LƯU",
            "File path to open" => "Đường dẫn file cần mở",
            "Save to NEW path" => "Lưu vào đường dẫn MỚI",
            "Find literal (case sensitive)" => "Tìm chính xác (phân biệt hoa thường)",
            "Replace all: find literal" => "Thay tất cả: nội dung cần tìm",
            "Replace all: replacement (Enter allows empty)" => {
                "Thay tất cả: nội dung mới (có thể để trống)"
            }
            "Command (F1 lists commands)" => "Nhập lệnh (F1 xem danh sách)",
            "Already open; switched to its tab" => "File đã mở; đã chuyển sang tab tương ứng",
            "No later heading" => "Không còn tiêu đề phía sau",
            "No other occurrence" => "Không còn chỗ trùng nào khác",
            "No word at the caret" => "Không có từ ở con trỏ",
            "No line there" => "Không có dòng ở đó",
            "One caret" => "Một con trỏ",
            "No earlier heading" => "Không còn tiêu đề phía trước",
            "Review is read-only; F8 or Esc returns to source" => {
                "Bản xem chỉ đọc; F8 hoặc Esc để về nguồn"
            }
            "Finding… edits paused" => "Đang tìm… tạm dừng sửa",
            "Replacing… edits paused" => "Đang thay thế… tạm dừng sửa",
            "unsupported encoding: only strict UTF-8 (optionally BOM) can be edited" => {
                "Mã hóa chưa được hỗ trợ: chỉ sửa được UTF-8 hợp lệ (có thể có BOM)"
            }
            "NUL/binary input is not supported; original file was not modified" => {
                "Chưa hỗ trợ dữ liệu nhị phân/NUL; file gốc được giữ nguyên"
            }
            "file changed outside; F2 reload takes it, Alt+S saves yours elsewhere" => {
                "file bị sửa từ bên ngoài; F2 reload lấy bản đó, Alt+S lưu bản của bạn ra nơi khác"
            }
            "document or destination is read-only" => "Tài liệu hoặc nơi lưu chỉ cho phép đọc",
            "symbolic links and non-regular files are refused; open the real file path" => {
                "Không mở liên kết tượng trưng hoặc file đặc biệt; hãy mở đường dẫn file thật"
            }
            "destination already exists; open it in a tab before editing instead of overwriting" => {
                "Đường dẫn đích đã tồn tại; hãy mở file đó trong một tab để chỉnh sửa"
            }
            "file changed while it was being read; retry opening" => {
                "File thay đổi trong khi đọc; hãy thử mở lại"
            }
            "Opened" => "Đã mở",
            "Saved" => "Đã lưu",
            "Reloaded" => "Đã tải lại",
            "Cancelled" => "Đã hủy",
            "No other tabs to close" => "Không có thẻ khác để đóng",
            "No tabs to close on the left" => "Không có thẻ nào bên trái để đóng",
            "No tabs to close on the right" => "Không có thẻ nào bên phải để đóng",
            "No saved tabs to close" => "Không có thẻ đã lưu để đóng",
            "No tabs to close" => "Không có thẻ để đóng",
            "Saving unsaved tabs, then closing; Esc cancels" => {
                "Đang lưu các thẻ chưa lưu rồi đóng; Esc để hủy"
            }
            "Document is read-only" | "document is read-only" => "Tài liệu chỉ cho phép đọc",
            "Contents need a review 94 columns wide; widen the window" => {
                "Mục lục cần vùng xem rộng 94 cột; hãy nới rộng cửa sổ"
            }
            "Not a prompt tab (*.prompt.md) · Alt+Shift+P starts one" => {
                "Không phải tab prompt (*.prompt.md) · Alt+Shift+P để tạo"
            }
            "Copied to internal clipboard" => "Đã sao chép vào bộ nhớ tạm của ứng dụng",
            "Copied to clipboard" => "Đã sao chép vào bộ nhớ tạm",
            "Nothing to copy" => "Không có gì để sao chép",
            "Copied through the terminal (OSC 52)" => "Đã sao chép qua terminal (OSC 52)",
            "Selection too large for OSC 52; copied to internal clipboard" => {
                "Vùng chọn quá lớn cho OSC 52; đã sao chép vào bộ nhớ tạm của ứng dụng"
            }
            "Pasting from system clipboard…" => "Đang dán từ bộ nhớ tạm hệ thống…",
            "Paste cancelled: the active tab changed" => "Đã hủy dán: thẻ đang mở đã thay đổi",
            "Clipboard is empty" => "Bộ nhớ tạm đang trống",
            "Empty input; cancelled" => "Nội dung trống; đã hủy",
            "Untitled buffer has no file to reload" => {
                "File chưa đặt tên chưa có dữ liệu trên đĩa để tải lại"
            }
            "Background operation in progress; typing is queued and applied when it completes" => {
                "Đang xử lý nền; phím gõ được giữ lại và áp dụng khi hoàn tất"
            }
            "Typing queue is full; further input is ignored until the background operation completes" => {
                "Hàng đợi phím đã đầy; phím gõ thêm bị bỏ qua cho tới khi xử lý nền hoàn tất"
            }
            "Cancelled; the document is unchanged" => "Đã hủy; tài liệu không đổi",
            "Saving unsaved tabs, then quitting; Esc cancels" => {
                "Đang lưu các thẻ chưa lưu rồi thoát; Esc để hủy"
            }
            "Quits when the save completes; Esc cancels" => "Sẽ thoát khi lưu xong; Esc để hủy",
            "Closes the tab when the save completes; Esc cancels" => {
                "Sẽ đóng tab khi lưu xong; Esc để hủy"
            }
            "Typing queue was full; input after it filled was ignored" => {
                "Hàng đợi phím đã đầy; phần gõ sau khi đầy đã bị bỏ qua"
            }
            "Background operation in progress; retry when complete" => {
                "Đang xử lý nền; hãy thử lại khi hoàn tất"
            }
            "File worker failed; document retained. Retry or save to a new path." => {
                "Tác vụ file gặp lỗi; nội dung được giữ lại. Thử lại hoặc lưu vào đường dẫn mới."
            }
            "Discard unsaved changes in this tab? Y discard / N cancel (Ctrl+S saves after cancel)" => {
                "Bỏ thay đổi chưa lưu trong tab này? Y bỏ / N hủy (Ctrl+S để lưu sau khi hủy)"
            }
            "Discard ALL unsaved tabs and quit? Y discard / N cancel (save tabs after cancel)" => {
                "Bỏ TẤT CẢ thay đổi chưa lưu và thoát? Y bỏ / N hủy (lưu các tab sau khi hủy)"
            }
            "Reload from disk and discard this tab's edits/history? Y reload / N cancel" => {
                "Tải lại từ đĩa và bỏ thay đổi/lịch sử của tab này? Y tải lại / N hủy"
            }
            "Match selected (F3 next)" => "Đã chọn kết quả (F3 tìm tiếp)",
            "No grapheme-aligned match" => "Không tìm thấy kết quả khớp trọn cụm ký tự",
            "F8 Source / Split / Review · review never changes the source" => {
                "F8 Nguồn / Chia đôi / Xem trước · chế độ xem giữ nguyên dữ liệu nguồn"
            }
            "Review supports Markdown, JSON/JSONL, XML, CSV/TSV, TOML, YAML and INI" => {
                "Xem trước hỗ trợ Markdown, JSON/JSONL, XML, CSV/TSV, TOML, YAML và INI"
            }
            "Rendering review… source remains editable in split view" => {
                "Đang dựng bản xem… có thể sửa nguồn ở chế độ chia đôi"
            }
            "Invalid data · fix the source to refresh review" => {
                "Dữ liệu chưa hợp lệ · sửa nguồn để cập nhật bản xem"
            }
            "Rendering review…" => "Đang dựng bản xem…",
            "Invalid data" => "Dữ liệu không hợp lệ",
            "Updating review…" => "Đang cập nhật bản xem…",
            "Source is unchanged; fix the marked line to refresh the review." => {
                "Nguồn không đổi; sửa dòng được đánh dấu để cập nhật bản xem."
            }
            "Arrows Cell · s Sort · / Filter · Enter Row · Esc Source" => {
                "Mũi tên Ô · s Sắp xếp · / Lọc · Enter Dòng · Esc Nguồn"
            }
            "Arrows Cell · s Sort · / Filter · Enter Row · c Copy · h Header · v View · Esc Source" => {
                "Mũi tên Ô · s Sắp xếp · / Lọc · Enter Dòng · c Chép · h Tiêu đề · v Kiểu xem · Esc Nguồn"
            }
            "Find in the whole file (lowercase ignores case for A to Z)" => {
                "Tìm trong cả file (chữ thường thì không phân biệt hoa thường A tới Z)"
            }
            "Filter rows: text · column:text · column>10 (empty clears)" => {
                "Lọc dòng: chữ · cột:chữ · cột>10 (để trống để xóa lọc)"
            }
            "Sorted ascending; s again for descending" => "Đã sắp xếp tăng dần; nhấn s để giảm dần",
            "Sorted descending; s again to unsort" => "Đã sắp xếp giảm dần; nhấn s để bỏ sắp xếp",
            "Original row order" => "Thứ tự dòng ban đầu",
            "Filter cleared" => "Đã xóa bộ lọc",
            "Filtering rows; Esc clears the filter" => "Đang lọc dòng; Esc để xóa bộ lọc",
            "Header row applies to delimited text only" => {
                "Dòng tiêu đề chỉ áp dụng cho văn bản phân cách"
            }
            "First row is now data" => "Dòng đầu giờ là dữ liệu",
            "First row is now the header" => "Dòng đầu giờ là tiêu đề",
            "Reviewing as a table; F2 › Review as table again returns" => {
                "Đang xem dạng bảng; F2 › Xem dạng bảng lần nữa để trở lại"
            }
            "Table review off" => "Đã tắt xem dạng bảng",
            "↑↓ Scroll · F8 View · Esc Source" => "↑↓ Cuộn · F8 Chế độ xem · Esc Về nguồn",
            "↑↓ Scroll · v Switch view · Alt+M Structure · F8 View · Esc Source" => {
                "↑↓ Cuộn · v Đổi kiểu xem · Alt+M Cấu trúc · F8 Chế độ · Esc Nguồn"
            }
            "Review worker failed; source retained" => {
                "Tác vụ xem trước gặp lỗi; nguồn được giữ nguyên"
            }
            "GUINEA NOTE\nResize to at least 30 × 9\nCtrl+Q to quit" => {
                "GUINEA NOTE\nCần tối thiểu 30 × 9 ô\nCtrl+Q để thoát"
            }
            "\n\nEnter accepts     Esc cancels" => "\n\nEnter chấp nhận     Esc hủy",
            "[Y] Confirm     [N / Esc] Keep working" => {
                "[Y] Xác nhận     [N / Esc] Tiếp tục làm việc"
            }
            "JSON · formatted view\n" => "JSON · bản xem có định dạng\n",
            "JSON · formatted view\n\n" => "JSON · bản xem có định dạng\n\n",
            "XML · structure view\n" => "XML · bản xem cấu trúc\n",
            "XML · structure view\n\n" => "XML · bản xem cấu trúc\n\n",
            "TOML · formatted view\n\n" => "TOML · bản xem có định dạng\n\n",
            "… Review limited to 100,000 display rows; source is complete." => {
                "… Bản xem giới hạn 100.000 dòng hiển thị; nguồn vẫn đầy đủ."
            }
            "[DOCTYPE retained in source; external entities are not loaded]" => {
                "[DOCTYPE được giữ trong nguồn; không tải thực thể bên ngoài]"
            }
            _ => return Cow::Borrowed(text),
        };
        Cow::Borrowed(translated)
    }

    /// Static status text is keyed by its English literal (see `tr`).
    /// Parameterized messages are built with [`Locale::render`] when they are
    /// set, so nothing is reverse-parsed here. The only remaining prefix rule
    /// covers OS read errors reported by components that do not know the
    /// locale (file picker and explorer statuses).
    pub fn message(self, text: &str) -> String {
        let translated = self.tr(text);
        if translated != text || self == Self::En {
            return translated.into_owned();
        }
        if let Some(tail) = text.strip_prefix("Cannot read ") {
            return format!("Không đọc được {tail}");
        }
        text.to_string()
    }

    /// Localized parameterized status messages.
    pub fn render(self, message: Msg<'_>) -> String {
        let vi = self == Self::Vi;
        match message {
            Msg::FindFilesProgress { files, matches } => {
                let (files, matches) = (
                    crate::review::grid_view::count(self, files),
                    crate::review::grid_view::count(self, matches),
                );
                if vi {
                    format!("Đang tìm… {files} file, {matches} kết quả · Esc hủy")
                } else {
                    format!("Searching… {files} files, {matches} matches · Esc cancels")
                }
            }
            Msg::FindFilesDone {
                matches,
                files,
                searched,
                cancelled,
            } => {
                let n = |v| crate::review::grid_view::count(self, v);
                match (vi, cancelled) {
                    (true, false) => format!(
                        "Tìm xong: {} kết quả trong {} file (đã tìm {} file) · Enter mở kết quả",
                        n(matches),
                        n(files),
                        n(searched)
                    ),
                    (true, true) => format!(
                        "Đã hủy: {} kết quả trong {} file cho tới lúc dừng",
                        n(matches),
                        n(files)
                    ),
                    (false, false) => format!(
                        "Found {} {} in {} {} ({} searched) · Enter opens a result",
                        n(matches),
                        if matches == 1 { "match" } else { "matches" },
                        n(files),
                        if files == 1 { "file" } else { "files" },
                        n(searched)
                    ),
                    (false, true) => format!(
                        "Cancelled: {} {} in {} {} so far",
                        n(matches),
                        if matches == 1 { "match" } else { "matches" },
                        n(files),
                        if files == 1 { "file" } else { "files" }
                    ),
                }
            }
            Msg::Opening(path) if vi => format!(
                "Đang mở {}… phím gõ được giữ lại",
                crate::paths::display(path).display()
            ),
            Msg::Opening(path) => format!(
                "Opening {}… typing is queued",
                crate::paths::display(path).display()
            ),
            Msg::Saving(path) if vi => {
                format!(
                    "Đang lưu {}… bạn có thể tiếp tục sửa",
                    crate::paths::display(path).display()
                )
            }
            Msg::Saving(path) => format!(
                "Saving {}… you can keep editing",
                crate::paths::display(path).display()
            ),
            Msg::Working(label) if vi => format!("{}… Esc để hủy", self.tr(label)),
            Msg::Working(label) => format!("{label}… Esc cancels"),
            Msg::AfterSaveCancelled { error, quit } if vi => format!(
                "{}; không lưu được nên đã hủy {}",
                self.tr(error),
                if quit { "thoát" } else { "đóng tab" }
            ),
            Msg::AfterSaveCancelled { error, quit } => format!(
                "{error}; not saved, so {} was cancelled",
                if quit { "quit" } else { "closing the tab" }
            ),
            Msg::SettingsSaveFailed(error) if vi => {
                format!("Đã áp dụng cho phiên này; lưu thiết lập thất bại: {error}")
            }
            Msg::SettingsSaveFailed(error) => {
                format!("Settings apply to this session; save failed: {error}")
            }
            Msg::UnknownCommand(command) if vi => {
                format!("Lệnh không tồn tại: {command}. F1 liệt kê các lệnh.")
            }
            Msg::UnknownCommand(command) => {
                format!("Unknown command: {command}. F1 lists commands.")
            }
            Msg::LargeFile { size, limit } if vi => format!(
                "{} vượt ngưỡng cảnh báo {}. Mở thì nạp cả file vào RAM; Xem chỉ đọc chỉ đọc các dòng trên màn hình. V xem / Y mở / N hủy",
                crate::file_info::bytes(size as usize),
                crate::file_info::bytes(limit as usize)
            ),
            Msg::LargeFile { size, limit } => format!(
                "{} exceeds the {} warning. Opening loads all of it into memory; View reads only the lines on screen. V view / Y open / N cancel",
                crate::file_info::bytes(size as usize),
                crate::file_info::bytes(limit as usize)
            ),
            Msg::CopyFailed(error) if vi => {
                format!("Không dùng được bộ nhớ tạm hệ thống; đã sao chép nội bộ: {error}")
            }
            Msg::CopyFailed(error) => {
                format!("System clipboard unavailable; copied internally: {error}")
            }
            Msg::CopyFellBack(error) if vi => {
                format!(
                    "Không dùng được bộ nhớ tạm hệ thống ({error}); đã chép qua terminal (OSC 52)"
                )
            }
            Msg::CopyFellBack(error) => {
                format!(
                    "System clipboard unavailable ({error}); copied through the terminal (OSC 52)"
                )
            }
            Msg::PasteFallback(error) if vi => {
                format!("Không dùng được bộ nhớ tạm hệ thống; đã dán bộ nhớ nội bộ: {error}")
            }
            Msg::PasteFallback(error) => {
                format!("System clipboard unavailable; pasted internal clipboard: {error}")
            }
            Msg::AgentSession { session, write } => format!(
                "{}: {session} · {}",
                if vi { "Phiên Agent" } else { "Agent session" },
                match (vi, write) {
                    (true, true) => "được ghi",
                    (true, false) => "chỉ đọc",
                    (false, true) => "write",
                    (false, false) => "read-only",
                }
            ),
            Msg::Marked(text) => {
                let mut shown: String = text.chars().take(40).collect();
                if shown.len() < text.len() {
                    shown.push('…');
                }
                if vi {
                    format!("Đã đánh dấu mọi chỗ “{shown}” · F2 mark-clear để xóa")
                } else {
                    format!("Marked every “{shown}” · F2 mark-clear removes marks")
                }
            }
            Msg::MarkBookmarked { lines, limited } => match (vi, limited) {
                (true, false) => format!("Đã đặt bookmark cho {lines} dòng có đánh dấu"),
                (false, false) => format!("Bookmarked {lines} line(s) with marks"),
                (true, true) => format!(
                    "Đã đặt bookmark cho {lines} dòng (giới hạn); các dòng sau chưa được đặt"
                ),
                (false, true) => {
                    format!("Bookmarked {lines} line(s), the limit; later lines were not")
                }
            },
            Msg::SessionRestored {
                files,
                unsaved,
                missing,
            } => {
                let mut text = match (vi, unsaved) {
                    (true, 0) => format!("Đã mở lại phiên trước: {files} thẻ"),
                    (true, u) => format!("Đã mở lại phiên trước: {files} thẻ, {u} thẻ chưa lưu"),
                    (false, 0) => format!("Previous session reopened: {files} tab(s)"),
                    (false, u) => {
                        format!("Previous session reopened: {files} tab(s), {u} unsaved")
                    }
                };
                if missing > 0 {
                    text.push_str(&if vi {
                        format!("; bỏ qua {missing} thẻ đã mất hoặc không mở được")
                    } else {
                        format!("; skipped {missing} missing or unreadable tab(s)")
                    });
                }
                text
            }
            Msg::HotExitFailed(error) if vi => {
                format!("Không giữ được thẻ chưa lưu ({error}). Lưu trước khi thoát?")
            }
            Msg::HotExitFailed(error) => {
                format!("Unsaved tabs could not be kept ({error}). Save before quitting?")
            }
            Msg::UpdateOut(version) if vi => {
                format!("Đã có Guinea Note {version} · F2 check-update để cập nhật")
            }
            Msg::UpdateOut(version) => {
                format!("Guinea Note {version} is out · F2 check-update to update")
            }
            Msg::OpenedEncoding(name) if vi => {
                format!("Đã mở bằng {name} · lưu giữ nguyên mã hóa · F2 Mã hóa để đổi")
            }
            Msg::OpenedEncoding(name) => {
                format!("Opened as {name} · saves keep it · F2 Encoding to change")
            }
            Msg::Carets(count) if vi => {
                format!("{count} con trỏ · gõ, xóa, dán ở mọi con trỏ · Esc trở về một")
            }
            Msg::Carets(count) => {
                format!("{count} carets · typing, Delete and paste act at each · Esc for one")
            }
            Msg::TooManyCarets(limit) if vi => format!("Vùng chọn khối tối đa {limit} dòng"),
            Msg::TooManyCarets(limit) => format!("A block can span at most {limit} lines"),
            Msg::FormatInvalid { line, column, what } if vi => {
                let what = match what {
                    "unterminated string" => "chuỗi chưa đóng",
                    "unterminated comment" => "chú thích chưa đóng",
                    "unexpected character" => "ký tự không hợp lệ",
                    "text after the end of the value" => "còn nội dung sau giá trị",
                    "unexpected bracket" => "dấu ngoặc không đúng chỗ",
                    "unmatched closing bracket" => "dấu đóng ngoặc thừa",
                    "mismatched bracket" => "dấu ngoặc không khớp",
                    "missing value" => "thiếu giá trị",
                    "unexpected colon" => "dấu hai chấm không đúng chỗ",
                    "unexpected comma" => "dấu phẩy không đúng chỗ",
                    "missing comma" => "thiếu dấu phẩy",
                    "missing colon" => "thiếu dấu hai chấm",
                    "missing closing bracket" => "thiếu dấu đóng ngoặc",
                    "unterminated quoted name" => "tên trong dấu nháy chưa đóng",
                    other => other,
                };
                format!("Không định dạng được: {what} ở dòng {line}, cột {column}")
            }
            Msg::FormatInvalid { line, column, what } => {
                format!("Cannot format: {what} at line {line}, column {column}")
            }
            Msg::Formatted(lines) if vi => {
                format!("Đã định dạng · {lines} dòng · Ctrl+Z để hoàn tác")
            }
            Msg::Formatted(lines) => format!("Formatted · {lines} lines · Ctrl+Z to undo"),
            Msg::FormatUnchanged if vi => "Đã đúng định dạng, không có gì thay đổi".into(),
            Msg::FormatUnchanged => "Already formatted; nothing changed".into(),
            Msg::FormatUnsupported(true) if vi => "Thu gọn dùng cho file JSON".into(),
            Msg::FormatUnsupported(true) => "Minify works in JSON files".into(),
            Msg::FormatUnsupported(false) if vi => "Định dạng dùng cho file JSON và SQL".into(),
            Msg::FormatUnsupported(false) => "Formatting works in JSON and SQL files".into(),
            Msg::MinifyComments if vi => {
                "Thu gọn sẽ nối chú thích // với code; hãy bỏ chú thích trước".into()
            }
            Msg::MinifyComments => {
                "Minify would join // comments with the code; remove them first".into()
            }
            Msg::FormatUnsafe if vi => "Định dạng sẽ làm đổi nội dung nên đã giữ nguyên".into(),
            Msg::FormatUnsafe => "Formatting would change the text, so it was left as is".into(),
            Msg::SettingsFileApplied {
                theme,
                applied,
                skipped,
            } if vi => {
                let what = if theme {
                    format!("Đã áp dụng giao diện Tùy chỉnh ({applied} màu)")
                } else {
                    format!("Đã áp dụng phím tắt ({applied} lệnh)")
                };
                if skipped.is_empty() {
                    what
                } else {
                    format!("{what} · bỏ qua: {skipped}")
                }
            }
            Msg::SettingsFileApplied {
                theme,
                applied,
                skipped,
            } => {
                let what = if theme {
                    format!("Custom theme applied ({applied} colours)")
                } else {
                    format!("Keybindings applied ({applied} actions)")
                };
                if skipped.is_empty() {
                    what
                } else {
                    format!("{what} · skipped: {skipped}")
                }
            }
            Msg::SettingsFileInvalid(error) if vi => {
                format!("File chưa đúng TOML nên chưa áp dụng: {error}")
            }
            Msg::SettingsFileInvalid(error) => format!("Not valid TOML, so not applied: {error}"),
            Msg::NoSymbols(language) if vi => {
                format!("Không có tiêu đề hay mục nào trong file {language} này")
            }
            Msg::NoSymbols(language) => {
                format!("No headings or sections in this {language} file")
            }
            Msg::Malformed(name) if vi => {
                format!("File không phải {name} hợp lệ; F2 Mã hóa để mở bằng mã hóa khác")
            }
            Msg::Malformed(name) => {
                format!("The file is not valid {name}; F2 Encoding to reopen with another")
            }
            Msg::SaveEncoding(name) if vi => format!("Lưu bằng {name}"),
            Msg::SaveEncoding(name) => format!("Saving as {name}"),
            Msg::ReopenEncoding(name) if vi => {
                format!("Mở lại bằng {name}: thay đổi chưa lưu của thẻ này sẽ bị bỏ.")
            }
            Msg::ReopenEncoding(name) => {
                format!("Reopen as {name}: this tab's unsaved edits are discarded.")
            }
            Msg::Unmappable {
                character,
                encoding,
            } if vi => {
                format!("Không lưu được: “{character}” không có trong {encoding}. Lưu bằng UTF-8?")
            }
            Msg::Unmappable {
                character,
                encoding,
            } => format!("Not saved: “{character}” is not in {encoding}. Save as UTF-8?"),
        }
    }
}

/// Status messages with parameters; see [`Locale::render`].
pub enum Msg<'a> {
    Opening(&'a std::path::Path),
    /// Find in Files still running.
    FindFilesProgress {
        files: usize,
        matches: usize,
    },
    /// Find in Files finished (or was cancelled with partial results).
    FindFilesDone {
        matches: usize,
        files: usize,
        searched: usize,
        cancelled: bool,
    },
    Saving(&'a std::path::Path),
    /// A background computation; the label is a static English key.
    Working(&'a str),
    SettingsSaveFailed(&'a str),
    UnknownCommand(&'a str),
    LargeFile {
        size: u64,
        limit: u64,
    },
    CopyFailed(&'a str),
    CopyFellBack(&'a str),
    PasteFallback(&'a str),
    AgentSession {
        session: &'a str,
        write: bool,
    },
    /// Mark All target; a document excerpt, shown verbatim (truncated).
    Marked(&'a str),
    /// Lines with a mark bookmarked by Mark → bookmark.
    MarkBookmarked {
        lines: usize,
        limited: bool,
    },
    /// The save a Quit/Close waited for failed; nothing was closed.
    AfterSaveCancelled {
        error: &'a str,
        quit: bool,
    },
    /// Previous session reopened; `missing` files no longer existed.
    SessionRestored {
        files: usize,
        unsaved: usize,
        missing: usize,
    },
    /// Hot exit could not write a draft; the quit question follows.
    HotExitFailed(&'a str),
    /// How many carets are active.
    Carets(usize),
    /// A block selection would make more carets than allowed.
    TooManyCarets(usize),
    /// Format or minify found a syntax error (1-based line and column).
    FormatInvalid {
        line: usize,
        column: usize,
        what: &'a str,
    },
    /// The text was formatted (or minified) into this many lines.
    Formatted(usize),
    /// Formatting would change nothing.
    FormatUnchanged,
    /// The language has no formatter; `true` for minify.
    FormatUnsupported(bool),
    /// Minify would join a `//` comment with code.
    MinifyComments,
    /// The safety check refused the result.
    FormatUnsafe,
    /// Go to section found nothing in a document of this language.
    NoSymbols(&'a str),
    /// A saved keybindings (or theme) file was applied.
    SettingsFileApplied {
        theme: bool,
        applied: usize,
        skipped: &'a str,
    },
    /// A saved keybindings or theme file could not be read as TOML.
    SettingsFileInvalid(&'a str),
    /// The file's bytes are not valid in the chosen encoding.
    Malformed(&'a str),
    /// A file was opened (or reloaded) in an encoding other than UTF-8.
    OpenedEncoding(&'a str),
    /// The daily check found a newer version.
    UpdateOut(guinea_update::Version),
    /// The tab will be saved in this encoding.
    SaveEncoding(&'a str),
    /// Reopening with this encoding drops the tab's unsaved edits.
    ReopenEncoding(&'a str),
    /// Saving refused: the file's encoding cannot hold this character.
    Unmappable {
        character: char,
        encoding: &'a str,
    },
}

pub const HELP_VI: &str = crate::keyboard::GUIDE_VI;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translates_ui_and_keeps_paths_intact() {
        assert_eq!(Locale::Vi.tr("EDITOR"), "SOẠN THẢO");
        assert_eq!(Locale::En.tr("EDITOR"), "EDITOR");
        assert_eq!(
            Locale::Vi.render(Msg::Saving(std::path::Path::new("D:/Saved/EDITOR.md"))),
            "Đang lưu D:/Saved/EDITOR.md… bạn có thể tiếp tục sửa"
        );
        assert!(toml::from_str::<crate::config::Config>("language = 'fr'").is_err());
        assert_eq!(
            toml::from_str::<crate::config::Config>("language = 'vi'")
                .unwrap()
                .language,
            Locale::Vi
        );
    }

    #[test]
    fn every_status_literal_has_a_vietnamese_translation() {
        // Status text is keyed by its English literal. A literal set as a
        // status (or returned as an unavailable-action reason) without a
        // catalog entry would silently show English in Vietnamese mode.
        let sources = [
            include_str!("app.rs"),
            include_str!("command_app.rs"),
            include_str!("modal_app.rs"),
            include_str!("mouse_app.rs"),
            include_str!("search_app.rs"),
            include_str!("agent.rs"),
            include_str!("workspace_render.rs"),
        ];
        let mut missing = Vec::new();
        for source in sources {
            let code = source.split("#[cfg(test)]").next().unwrap_or(source);
            for line in code.lines() {
                if !(line.contains("message = ")
                    || line.contains("Some(\"")
                    || line.contains("Copied::"))
                {
                    continue;
                }
                for (index, part) in line.split('"').enumerate() {
                    let literal = index % 2 == 1
                        && part.chars().next().is_some_and(char::is_uppercase)
                        && part.contains(' ');
                    if literal && Locale::Vi.tr(part) == part {
                        missing.push(part.to_string());
                    }
                }
            }
        }
        assert!(missing.is_empty(), "untranslated status text: {missing:#?}");
    }
}
