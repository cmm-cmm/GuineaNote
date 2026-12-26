//! Portable tab navigation and a keyboard guide readable at every supported size.
use crossterm::event::KeyEvent;
#[cfg(test)]
use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::text::Line;
use unicode_segmentation::UnicodeSegmentation;

/// Tab switching keys, valid in tab-safe dialogs; defined by the keymap.
pub fn tab_command(key: KeyEvent) -> Option<&'static str> {
    crate::commands::tab_command(key)
}

pub const GUIDE_EN: &str = "Guinea Note — keyboard guide

F1 Help · Esc close a dialog · F2 action list
F2: arrows choose, Enter runs, typing filters

TABS
Ctrl+P / F12 manage all tabs
F6 previous / F7 next tab
Alt+Right / Alt+Left next / previous tab
Ctrl+Tab / Ctrl+Shift+Tab when delivered by terminal
Ctrl+PageDown / Ctrl+PageUp next / previous tab
On the last tab next stays there unless F9 Settings wraps tab switching
Alt+1 Alt+2 Alt+3 Alt+4 Alt+5 Alt+6 Alt+7 Alt+8 go to that tab · Alt+9 last tab
Ctrl+N / Ctrl+T new · Ctrl+W close
Alt+Shift+W or right-click a tab: close others, left, right, saved, all
Manager opens on the tab you used before: Ctrl+P then Enter goes back
Manager: type to filter · Ctrl+U clear
Manager: arrows / Tab / Shift+Tab choose
Manager: Enter switch · Ctrl+S save · Ctrl+W close · Ctrl+D compare

FIND / REPLACE — Ctrl+F or Ctrl+H
One panel, both fields always available
Ctrl+F query · Ctrl+H replacement · Ctrl+U clear field
Tab / Shift+Tab fields, results and buttons
Enter activates a focused button; results Enter returns
Enter / F3 next · Shift+Enter / Shift+F3 previous
Ctrl+R replace one · Alt+A replace all
Alt+C match case on/off · Alt+W whole word on/off · Alt+R regex on/off
Regex: ^/$ per line, $1 or ${name} in the replacement, no look-around
Ctrl+Shift+R also replaces all where supported
Esc close · Ctrl+Z undo in editor · Ctrl+S save

FIND IN FILES — Ctrl+F3 (Ctrl+Shift+F where supported)
Find, folder and file filters (*.rs *.md, !target excludes); Alt+C/W/R options
Results tab grouped by file · Enter opens the result · Esc cancels a search
F2 result-next / result-prev step through results; open tabs are searched as edited

FILES AND EDITING
Ctrl+O open (file picker) · Ctrl+S save
Alt+S / Ctrl+Shift+S save as · Ctrl+L go to line
Ctrl+Z / Ctrl+Y undo / redo · Ctrl+A select all
Ctrl+C / Ctrl+X / Ctrl+V copy / cut / paste (system clipboard)
Arrows move · Shift selects · Ctrl+Home/End start/end
Ctrl+Q quit; dirty tabs require confirmation

EDITING
Ctrl+Left / Ctrl+Right previous / next word (also Alt+B / Alt+F)
Ctrl+Shift+Left / Ctrl+Shift+Right select by word
Ctrl+Backspace / Alt+Backspace delete previous word
Ctrl+Delete / Alt+D delete next word
Tab / Shift+Tab indent / outdent selected lines
Enter keeps the line's indentation
Home code start, again line start · Esc clears the selection
Double-click selects a word, triple-click the line
Ctrl+/ toggle line comment
Alt+J matching bracket · Alt+Shift+J select to it
Alt+Shift+arrows block select · Alt+click / Alt+drag carets, block
Alt+N next occurrence · Alt+Shift+N every one · Ctrl+Alt+Up / Ctrl+Alt+Down caret above, below
Ctrl+D duplicate line or selection
Alt+Up / Alt+Down move line(s) up / down
Ctrl+C / Ctrl+X without a selection: whole line
Typing is one Undo step until a pause or caret move
Ctrl+F2 bookmark · Alt+F2 / Shift+F2 next / previous bookmark
Click a line number to toggle its bookmark
Change history margin: amber ▌ unsaved, green ┃ saved since opening
F2 change-next / change-prev jump between changed lines
Ctrl+Space complete the word from open tabs (↑↓ choose, Enter/Tab insert, Esc close)
F2 compare-tabs compare with the previous tab · n / p change · Enter opens the line · r again
Selecting text highlights its other visible occurrences
Alt+Shift+F format JSON or SQL (selection or file) · F2 minify-json one line
Ctrl+R go to a heading or section · F2 next-section / prev-section
Ctrl+\\ split the editor: two tabs side by side (again to close) · Alt+W other side
F2 edit-keybindings / edit-theme your own keys and colours (saving applies them)
F2 line tools: sort-lines, remove-duplicate-lines, remove-empty-lines,
  trim-trailing, reverse-lines, join-lines, tabs-to-spaces,
  leading-spaces-to-tabs, upper-case, lower-case, title-case, toggle-comment
F2 eol-lf / eol-crlf convert every line ending (one Undo step)

AI PROMPTS (*.prompt.md)
F2 new-prompt a prompt from a template, saved in the prompt library
Alt+Shift+P new prompt: blank or from a template · Alt+Shift+T insert a template
Alt+Shift+C copy the finished prompt (asks for empty {{variables}} first)
Alt+Shift+R send the prompt (or the selection) to the local AI; again cancels
Alt+Shift+A put a quick action's AI answer back in place of the text it read
Alt+Shift+X choose the prompt's AI context (Enter runs it · Space only chooses)
  the choice is kept as the prompt's own context: line (translate, summarize …)
Alt+Shift+G go between a prompt and its AI answer
Alt+Shift+V fill in the {{variables}} · Alt+Shift+I insert another tab's text
{{file:data.csv}} includes a file when copying · guinea --mcp serves prompts to AI apps

VIEW
Alt+Z word wrap on/off (remembered)
Ctrl+Up / Ctrl+Down scroll one row · caret stays
Alt+PageUp / Alt+PageDown scroll left / right
Mouse wheel scrolls; hold Shift to scroll sideways
Drag the scrollbars on the panel border
File picker: arrows choose · Tab complete · Alt+Up parent
File picker: Ctrl+R recent files (F2 open-recent) · Delete forgets one
F11 / Shift+F11 focus mode · F9 settings · F10 file details
F2 check-update (or the version in the top bar) look for a new version and update
F8 split/review chooser: arrows or Tab, Enter apply
F8 in an AI answer: view / raw text, same tab
Shift+F8 / Alt+F8 close split or review and return to source
Review: arrows / PgUp/PgDn / Home/End · Space page · u/d half page · ] / [ next/previous heading · Esc source
Alt+M Markdown contents · Tab focus outline
v switches view: grid / cards / tree / formatted
Data grid: arrows move the cell · Ctrl+Left/Right first/last column
Data grid: s sort · / filter (text, col:text, col>10) · Esc clears
Data grid: Enter record + column stats · c copy cell · C copy row
Data grid: p send the rows shown (filtered, sorted) to a prompt as Markdown, CSV or JSON
Data grid: h header row on/off · F2 review-table any text as a table

LARGE FILES (V at the large-file question)
Read-only view: only the lines on screen are read, the index builds meanwhile
Arrows / PgUp / PgDn / Ctrl+Home / Ctrl+End move · ← → scroll sideways
Ctrl+F find in the whole file · F3 / n next · Shift+F3 / N previous · Esc stops
Ctrl+G go to line · Shift+arrows select lines · Ctrl+C copy them

DIALOGS
Settings: ↑↓ / Tab / Shift+Tab choose language or word wrap
Settings: ← → / Space change · Enter apply · Esc cancel
Confirm: Tab / arrows choose · Enter the focused button · Esc cancel
S save · D don't save / discard · K keep unsaved tabs open · Y reload / open · V view read-only · N cancels
Input: Ctrl+U clear · Enter submit · Esc cancel
Help: arrows / PgUp/PgDn scroll · Home/End jump

WHEN THE TERMINAL KEEPS A KEY
F2 runs every action by name
Windows Terminal F11 fullscreen: use Shift+F11
Ctrl+Tab / Ctrl+PageUp switch terminal tabs: use F6 / F7
GNU screen prefix Ctrl+A: F2 select-all
Ctrl+Backspace sent as Ctrl+H on Unix: use Alt+Backspace

UTF-8, UTF-16 and legacy code pages (F2 Encoding) · resident memory · periodic draft recovery";

pub const GUIDE_VI: &str = "Guinea Note — hướng dẫn phím tắt

F1 Trợ giúp · Esc đóng hộp thoại · F2 danh sách thao tác
F2: mũi tên chọn, Enter chạy, gõ để lọc

QUẢN LÝ THẺ
Ctrl+P / F12 quản lý toàn bộ thẻ
F6 thẻ trước / F7 thẻ sau
Alt+Right / Alt+Left thẻ sau / thẻ trước
Ctrl+Tab / Ctrl+Shift+Tab khi terminal truyền được
Ctrl+PageDown / Ctrl+PageUp thẻ sau / thẻ trước
Ở thẻ cuối, thẻ sau giữ nguyên trừ khi bật chuyển thẻ vòng tròn trong F9
Alt+1 Alt+2 Alt+3 Alt+4 Alt+5 Alt+6 Alt+7 Alt+8 đến thẻ đó · Alt+9 thẻ cuối
Ctrl+N / Ctrl+T tạo thẻ · Ctrl+W đóng thẻ
Alt+Shift+W hoặc nhấp phải vào thẻ: đóng thẻ khác, trái, phải, đã lưu, tất cả
Danh sách mở ở thẻ vừa dùng trước đó: Ctrl+P rồi Enter để quay lại
Danh sách: gõ để lọc · Ctrl+U xóa lọc
Danh sách: mũi tên / Tab / Shift+Tab chọn
Danh sách: Enter chuyển · Ctrl+S lưu · Ctrl+W đóng · Ctrl+D so sánh

TÌM / THAY THẾ — Ctrl+F hoặc Ctrl+H
Một bảng chung, luôn có đủ hai ô nhập
Ctrl+F ô tìm · Ctrl+H ô thay · Ctrl+U xóa ô
Tab / Shift+Tab qua ô nhập, kết quả và các nút
Enter kích hoạt nút; Enter ở kết quả về soạn thảo
Enter / F3 sau · Shift+Enter / Shift+F3 trước
Ctrl+R thay một · Alt+A thay tất cả
Alt+C bật/tắt phân biệt hoa thường · Alt+W bật/tắt khớp cả từ · Alt+R bật/tắt regex
Regex: ^/$ theo từng dòng, $1 hoặc ${tên} trong ô thay, không hỗ trợ look-around
Ctrl+Shift+R cũng thay tất cả nếu terminal hỗ trợ
Esc đóng · Ctrl+Z hoàn tác ở editor · Ctrl+S lưu

TÌM TRONG NHIỀU FILE — Ctrl+F3 (Ctrl+Shift+F nếu terminal hỗ trợ)
Nội dung, thư mục và bộ lọc file (*.rs *.md, !target để loại); Alt+C/W/R tùy chọn
Thẻ kết quả theo từng file · Enter mở kết quả · Esc hủy lượt tìm
F2 result-next / result-prev qua từng kết quả; thẻ đang mở được tìm theo bản đang sửa

FILE VÀ SOẠN THẢO
Ctrl+O mở (chọn file) · Ctrl+S lưu
Alt+S / Ctrl+Shift+S lưu thành · Ctrl+L đến dòng
Ctrl+Z / Ctrl+Y hoàn tác / làm lại · Ctrl+A chọn hết
Ctrl+C / Ctrl+X / Ctrl+V sao chép / cắt / dán (bộ nhớ tạm hệ thống)
Mũi tên di chuyển · Shift chọn · Ctrl+Home/End đầu/cuối
Ctrl+Q thoát; thay đổi chưa lưu cần xác nhận

SOẠN THẢO
Ctrl+Left / Ctrl+Right từ trước / sau (hoặc Alt+B / Alt+F)
Ctrl+Shift+Left / Ctrl+Shift+Right chọn theo từ
Ctrl+Backspace / Alt+Backspace xóa từ phía trước
Ctrl+Delete / Alt+D xóa từ phía sau
Tab / Shift+Tab thụt / lùi lề các dòng đã chọn
Enter giữ thụt lề của dòng
Home về đầu mã, bấm lần nữa về đầu dòng · Esc bỏ vùng chọn
Nhấp đúp chọn một từ, nhấp ba lần chọn cả dòng
Ctrl+/ bật/tắt comment dòng
Alt+J đến dấu ngoặc tương ứng · Alt+Shift+J chọn đến đó
Alt+Shift+mũi tên chọn khối · Alt+click / Alt+kéo thêm con trỏ, chọn khối
Alt+N chọn thêm chỗ trùng · Alt+Shift+N mọi chỗ · Ctrl+Alt+Up / Ctrl+Alt+Down con trỏ trên, dưới
Ctrl+D nhân đôi dòng hoặc vùng chọn
Alt+Up / Alt+Down đưa dòng lên / xuống
Ctrl+C / Ctrl+X khi không chọn: cả dòng
Gõ liên tục là một bước hoàn tác tới khi dừng hoặc di chuyển
Ctrl+F2 bookmark · Alt+F2 / Shift+F2 bookmark sau / trước
Nhấp vào số dòng để bật/tắt bookmark
Lề lịch sử thay đổi: ▌ cam là chưa lưu, ┃ xanh là đã lưu từ lúc mở
F2 change-next / change-prev nhảy giữa các dòng đã sửa
Ctrl+Space gợi ý từ lấy từ các thẻ đang mở (↑↓ chọn, Enter/Tab chèn, Esc đóng)
F2 compare-tabs so sánh với thẻ trước · n / p chỗ khác · Enter mở dòng · r so sánh lại
Chọn nội dung 1 dòng sẽ tô nền các chỗ trùng đang hiển thị
Alt+Shift+F định dạng JSON hoặc SQL (vùng chọn hoặc cả file) · F2 minify-json gộp một dòng
Ctrl+R đi tới tiêu đề hoặc mục · F2 next-section / prev-section
Ctrl+\\ chia đôi màn hình: hai thẻ cạnh nhau (lần nữa để đóng) · Alt+W sang bên kia
F2 edit-keybindings / edit-theme phím tắt và màu của riêng bạn (lưu là áp dụng)
Công cụ dòng trong F2: sort-lines, remove-duplicate-lines, remove-empty-lines,
  trim-trailing, reverse-lines, join-lines, tabs-to-spaces,
  leading-spaces-to-tabs, upper-case, lower-case, title-case, toggle-comment
F2 eol-lf / eol-crlf đổi mọi kiểu xuống dòng (một bước hoàn tác)

PROMPT AI (*.prompt.md)
F2 new-prompt tạo prompt từ mẫu, lưu trong thư viện prompt
Alt+Shift+P prompt mới: trống hoặc từ mẫu · Alt+Shift+T chèn mẫu
Alt+Shift+C chép prompt hoàn chỉnh (hỏi các {{biến}} còn trống trước)
Alt+Shift+R gửi prompt (hoặc vùng chọn) tới AI local; bấm lại để hủy
Alt+Shift+A thay đoạn thao tác nhanh đã đọc bằng câu trả lời AI
Alt+Shift+X chọn ngữ cảnh AI cho prompt (Enter chạy · Space chỉ chọn)
  lựa chọn được ghi vào dòng context: của prompt (dịch, tóm tắt …)
Alt+Shift+G qua lại giữa prompt và câu trả lời AI của nó
Alt+Shift+V điền {{biến}} · Alt+Shift+I chèn nội dung của tab khác
{{file:du_lieu.csv}} chèn file khi chép · guinea --mcp đưa prompt cho các ứng dụng AI

HIỂN THỊ
Alt+Z bật/tắt tự xuống dòng (được ghi nhớ)
Ctrl+Up / Ctrl+Down cuộn một hàng · con trỏ giữ nguyên
Alt+PageUp / Alt+PageDown cuộn sang trái / phải
Lăn chuột để cuộn; giữ Shift khi lăn để cuộn ngang
Kéo thanh cuộn trên viền khung
Chọn file: mũi tên chọn · Tab điền · Alt+Up thư mục cha
Chọn file: Ctrl+R file gần đây (F2 open-recent) · Delete bỏ một mục
F11 / Shift+F11 tập trung · F9 thiết lập · F10 thông tin file
F2 check-update (hoặc bấm số phiên bản ở thanh trên) tìm bản mới và cập nhật
F8 chọn xem: mũi tên hoặc Tab, Enter áp dụng
F8 trong tab trả lời AI: xem / thô, cùng tab
Shift+F8 / Alt+F8 đóng xem song song hoặc xem trước, về nguồn
Xem trước: mũi tên / PgUp/PgDn / Home/End · Space trang · u/d nửa trang · ] / [ tiêu đề sau/trước · Esc nguồn
Alt+M mục lục Markdown · Tab chuyển vùng mục lục
v đổi kiểu xem: bảng / thẻ / cây / định dạng
Bảng dữ liệu: mũi tên di chuyển ô · Ctrl+Left/Right cột đầu/cuối
Bảng dữ liệu: s sắp xếp · / lọc (chữ, cột:chữ, cột>10) · Esc xóa lọc
Bảng dữ liệu: Enter bản ghi + thống kê cột · c chép ô · C chép dòng
Bảng dữ liệu: p gửi các dòng đang hiện (đã lọc, sắp xếp) vào prompt dạng Markdown, CSV hoặc JSON
Bảng dữ liệu: h bật/tắt dòng tiêu đề · F2 review-table xem văn bản dạng bảng

FILE RẤT LỚN (V ở câu hỏi file lớn)
Xem chỉ đọc: chỉ đọc các dòng trên màn hình, chỉ mục dòng dựng song song
Mũi tên / PgUp / PgDn / Ctrl+Home / Ctrl+End di chuyển · ← → cuộn ngang
Ctrl+F tìm cả file · F3 / n tiếp · Shift+F3 / N trước · Esc dừng
Ctrl+G tới dòng · Shift+mũi tên chọn dòng · Ctrl+C chép

HỘP THOẠI
Thiết lập: ↑↓ / Tab / Shift+Tab chọn ngôn ngữ hoặc tự xuống dòng
Thiết lập: ← → / Space đổi · Enter áp dụng · Esc hủy
Xác nhận: Tab / mũi tên chọn · Enter bấm nút đang chọn · Esc hủy
S lưu · D không lưu / bỏ · K giữ lại thẻ chưa lưu · Y tải lại / mở · V xem chỉ đọc · N hủy
Ô nhập: Ctrl+U xóa · Enter gửi · Esc hủy
Trợ giúp: mũi tên / PgUp/PgDn cuộn · Home/End đầu/cuối

KHI TERMINAL GIỮ PHÍM
F2 chạy mọi thao tác theo tên
Windows Terminal dùng F11 toàn màn hình: dùng Shift+F11
Ctrl+Tab / Ctrl+PageUp đổi thẻ terminal: dùng F6 / F7
GNU screen dùng Ctrl+A: F2 select-all
Unix gửi Ctrl+Backspace thành Ctrl+H: dùng Alt+Backspace

UTF-8, UTF-16 và bảng mã cũ (F2 Mã hóa) · dữ liệu trong RAM · khôi phục bản nháp";

pub fn help_lines(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines: Vec<String> = Vec::new();
    for source in text.lines() {
        let first_row = lines.len();
        // Word wrap: a row breaks at the last space that fits; only a word
        // longer than the row is split between graphemes.
        let mut line = String::new();
        let mut cells = 0;
        let mut break_at: Option<(usize, usize)> = None; // (byte, cells) after the space
        for grapheme in source.graphemes(true) {
            let count = Line::from(grapheme).width();
            if cells + count > width && !line.is_empty() {
                match break_at.filter(|&(at, _)| at < line.len()) {
                    Some((at, used)) if grapheme != " " => {
                        let rest = line.split_off(at);
                        lines.push(line.trim_end().to_string());
                        line = rest;
                        cells -= used;
                    }
                    _ => {
                        lines.push(std::mem::take(&mut line).trim_end().to_string());
                        cells = 0;
                    }
                }
                break_at = None;
                if grapheme == " " && line.is_empty() {
                    continue;
                }
            }
            line.push_str(grapheme);
            cells += count;
            if grapheme == " " {
                break_at = Some((line.len(), cells));
            }
        }
        lines.push(line);
        // No lone last word ("F9" on a row of its own): the word before it
        // moves down too when both fit.
        let rows = lines.len() - first_row;
        if rows >= 2 && !lines[lines.len() - 1].trim().contains(' ') {
            let last = lines[lines.len() - 1].trim().to_string();
            let previous = &lines[lines.len() - 2];
            if let Some((head, word)) = previous.trim_end().rsplit_once(' ')
                && !head.trim().is_empty()
            {
                let joined = format!("{word} {last}");
                if Line::from(joined.as_str()).width() <= width {
                    let head = head.trim_end().to_string();
                    let n = lines.len();
                    lines[n - 2] = head;
                    lines[n - 1] = joined;
                }
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn help_lines_wrap_between_words() {
        let lines = help_lines(
            "F1 Trợ giúp · Esc đóng hộp thoại · F2 danh sách thao tác",
            30,
        );
        assert_eq!(
            lines,
            [
                "F1 Trợ giúp · Esc đóng hộp",
                "thoại · F2 danh sách thao tác"
            ]
        );
        for line in &lines {
            assert!(Line::from(line.as_str()).width() <= 30);
        }
        // No lone last word on a row of its own.
        let lines = help_lines(
            "Ở thẻ cuối, thẻ sau giữ nguyên trừ khi bật chuyển thẻ vòng tròn trong F9",
            70,
        );
        assert_eq!(
            lines,
            [
                "Ở thẻ cuối, thẻ sau giữ nguyên trừ khi bật chuyển thẻ vòng tròn",
                "trong F9"
            ]
        );
        // A word longer than the row still splits.
        assert_eq!(help_lines("abcdefgh ij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(help_lines("a\n\nb", 10), ["a", "", "b"]);
    }
    #[test]
    fn reverse_tab_and_alternative_keys_do_not_depend_on_shift_encoding() {
        assert_eq!(
            tab_command(KeyEvent::new(KeyCode::F(6), KeyModifiers::NONE)),
            Some("prev")
        );
        assert_eq!(
            tab_command(KeyEvent::new(KeyCode::F(7), KeyModifiers::NONE)),
            Some("next")
        );
        for key in [
            KeyEvent::new(KeyCode::BackTab, KeyModifiers::CONTROL),
            KeyEvent::new(KeyCode::Tab, KeyModifiers::CONTROL | KeyModifiers::SHIFT),
            KeyEvent::new(KeyCode::Left, KeyModifiers::ALT),
            KeyEvent::new(KeyCode::F(6), KeyModifiers::SHIFT),
        ] {
            assert_eq!(tab_command(key), Some("prev"));
        }
        assert_eq!(
            tab_command(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
            None
        );
        assert_eq!(
            tab_command(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE)),
            None
        );
        assert_eq!(
            tab_command(KeyEvent::new(
                KeyCode::Char('p'),
                KeyModifiers::CONTROL | KeyModifiers::ALT
            )),
            None
        );
    }

    #[test]
    fn help_wraps_without_losing_vietnamese_or_splitting_graphemes() {
        let text = "e\u{301} 👩‍💻 界 Việt ".repeat(8);
        for width in [22, 30, 76] {
            let lines = help_lines(&text, width);
            // Every word survives whole; rows break only between words.
            let words: Vec<&str> = text.split_whitespace().collect();
            let joined = lines.join(" ");
            assert_eq!(joined.split_whitespace().collect::<Vec<_>>(), words);
            assert!(
                lines
                    .iter()
                    .all(|line| Line::from(line.as_str()).width() <= width)
            );
            assert!(
                lines
                    .iter()
                    .all(|line| !line.starts_with('\u{301}') && !line.starts_with('\u{200d}'))
            );
        }
    }
}
