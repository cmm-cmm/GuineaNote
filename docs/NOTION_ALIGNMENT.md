# Đối chiếu quyết định Notion — 10/11/2026

## Cập nhật 13/12/2026 — bỏ winget

- Chủ dự án quyết định bỏ hẳn winget. Đã xóa job winget trong `release.yml`,
  `scripts/release/winget.py`, `packaging/winget/` và mọi chỗ nhắc winget trong
  README, website và `llms*.txt`. Các mục cũ bên dưới giữ nguyên làm lịch sử.
  Trang Notion về kế hoạch phát hành chưa được cập nhật theo quyết định này.

## Cập nhật 29/11/2026 — v0.1.4, npm qua Trusted Publishing

- **v0.1.4** (chỉ Windows x64, tag trên `bac964e`): tự xuống dòng, cuộn dọc và
  ngang không dời con trỏ, bản đồ trang; Thiết lập F10 có thêm hai tùy chọn tự
  xuống dòng và bản đồ trang. Đây là bản đầu tiên do `release.yml` tự phát hành
  khi `main` nhận version mới (run 46239877036).
- npm: lần chạy đầu lỗi `E404` vì chưa có Trusted Publisher. Chủ dự án đã thêm
  cho cả hai gói (chỉ bật "Allow npm publish"), chạy lại job lỗi thì publish
  `@cmm_cmm/guinea-note-win32-x64@0.1.4` rồi `guinea-note@0.1.4`, có provenance.
  `npx guinea-note@0.1.4 --version` in 0.1.4.
- winget: job bỏ qua vì chưa có `WINGET_TOKEN`; PR #480530 vẫn chờ ký CLA.
- Website ở 0.1.4 cho `/` và `/vi/` (Workers Builds tự deploy).
- Cổng Windows: 239 test; các mẫu >50 ms đã điều tra trong
  `docs/diagnostics/release-0.1.4-gate/` (không do editor, chạy lại đều đạt).
- Notion: trang chính (callout, cài đặt, trạng thái, lịch sử checkpoint 14–15,
  lộ trình, việc cần làm), trang kế hoạch phát hành (trạng thái, kênh, lịch sử
  v0.1.4); task Trusted Publisher chuyển **Done**; thuộc tính Phiên bản source
  `bac964e`, Đối chiếu 29/11.

## Cập nhật 15/11/2026 — website, việc cần làm và dọn dẹp Notion

- Website https://guineanote.konexforge.com/ (song ngữ: `/` tiếng Anh, `/vi/`
  tiếng Việt) từ `site/`; trang Notion chính và trang kế hoạch phát hành có link.
- Việc cần làm chuyển vào database **Tasks** (gắn với project Guinea Note):
  - In progress: winget — ký CLA và hoàn tất duyệt PR #480530.
  - Up next: gửi sitemap lên Google Search Console và Bing Webmaster Tools;
    thêm Trusted Publisher npm cho hai gói (trước bản 0.1.4).
  - Not started: liên kết website từ konexforge.com; secret `WINGET_TOKEN`;
    nối lại build và kiểm tra Linux.
  - Done: phát hành v0.1.3 (GitHub, npm); workflow tự phát hành; website;
    tự deploy website khi push lên `main` bằng Cloudflare Workers Builds
    (trigger "Deploy default branch", không cần token Cloudflare trong GitHub;
    đã kiểm chứng với commit `4bff404`).
- Dọn dẹp: phần "Tạm dừng 10/11" ở đầu trang chính chuyển nguyên văn sang
  trang con "Lưu trữ — Ghi chú tạm dừng phát triển (10/11/2026)" trong Lưu trữ
  lịch sử; callout v0.1.2 của trang kế hoạch chuyển sang trang lưu trữ kế hoạch;
  các ghi chú "GitHub Actions tắt/build tay" đã lỗi thời được đánh dấu thay thế.
- Thuộc tính project: Stage giữ **In Progress** (còn winget, Linux, M9),
  Tình trạng kỹ thuật **CI đạt**, Phiên bản source `4d3718d`, Đối chiếu 15/11.

## Cập nhật 15/11/2026 — v0.1.3, npm, tự động phát hành

- **v0.1.3** (chỉ Windows x64, tag trên `8d0daa8`): sửa lỗi lưu file khi chạy
  elevated ("Run as administrator") do CI phát hiện, khôi phục phiên với đường
  dẫn 8.3; README trên npm giống GitHub. CI xanh trên Windows và Linux.
- npm: 0.1.2 và 0.1.3 đã được npm duyệt và phát hành. Đã kiểm từ registry:
  `npx guinea-note --version` in 0.1.3, binary trùng SHA-256 với bản phát hành,
  trang npm hiển thị README của v0.1.3.
- winget: PR #480530 đã chuyển sang manifest 0.1.3; các bước kiểm tra tự động
  01–06 đạt; chờ chủ dự án ký CLA và moderator duyệt.
- **Tự động phát hành khi merge vào `main`** (quyết định của chủ dự án):
  `.github/workflows/release.yml` chỉ phát hành khi version trong `Cargo.toml`
  chưa có tag; chạy CI, build Windows, kiểm tra archive, tạo tag và GitHub
  Release, publish npm qua Trusted Publishing (không lưu token), gửi winget
  qua wingetcreate (sau khi gói đầu tiên được merge). Chỉ Windows trong lúc
  Linux tạm dừng. Thay cho D2 "build bằng tay" từ bản sau 0.1.3; gate độ trễ
  vẫn chạy local trên `dev` trước khi merge.
- Việc của chủ dự án: thêm Trusted Publisher trên npmjs.com cho hai gói, tạo
  secret `WINGET_TOKEN` (token classic, quyền `public_repo`), ký CLA trên
  #480530.

## Cập nhật 15/11/2026 — v0.1.2 cho Windows, CI, winget

Áp dụng chuẩn phân phối Notion ngày 14/11 (người dùng không cần Rust;
`cargo install` chỉ dành cho developer). Quyết định của chủ dự án ngày 15/11:

- Tạm dừng Docker/WSL và kiểm tra bản build Linux. v0.1.2 **chỉ phát hành
  Windows x64**; Linux x64 vẫn dùng v0.1.1.
- Bật lại GitHub Actions với một workflow chỉ kiểm tra (fmt, Clippy, test trên
  Windows và Linux). Thay cho D2 "không có workflow"; build, tag và publish vẫn
  làm tay.
- npm: tên không scope `guinea-note-win32-x64` bị chặn vì spam; gói nền tảng
  đổi sang `@cmm_cmm/guinea-note-win32-x64` (launcher vẫn `guinea-note`). Cả hai
  đã publish nhưng npm đang giữ để xét duyệt, registry chỉ có bản giữ chỗ
  `0.0.0-stage`; `npx guinea-note` chưa dùng được.
- winget: đã mở [microsoft/winget-pkgs#480530](https://github.com/microsoft/winget-pkgs/pull/480530);
  chờ ký CLA và duyệt.
- CI phát hiện lỗi lưu file khi chạy elevated (có từ v0.1.1); dự kiến sửa ở 0.1.3.

Chi tiết: [RELEASE.md](RELEASE.md), [trạng thái](IMPLEMENTATION_STATUS.md).

## Cập nhật 13/11/2026 — hợp nhất và dọn dẹp Notion

Cấu trúc Notion hiện hành (dọn dẹp ngày 13/11). Nội dung cũ được lưu nguyên
văn, không xóa trang nào.

| Trang | Vai trò |
| --- | --- |
| [Guinea Note](https://app.notion.com/p/41127da1dc088160b076e368c4858aad) (Projects) | Trang chính. Gồm: cài đặt, định hướng, bảng quyết định đã chốt, trạng thái hiện tại, lịch sử tóm tắt, lộ trình, quyết định còn mở, mục lục tài liệu. Icon và banner là logo dự án |
| [Kế hoạch phát hành Guinea Note (Windows/Linux)](https://app.notion.com/p/41627da1dc0881dfab31d15c68def688) | Kế hoạch phát hành duy nhất, bản sao của `docs/RELEASE.md`: kênh, D1–D6, runbook, cổng nghiệm thu, cách xử lý khi có lỗi, lịch sử phát hành. Bản cũ lưu ở trang con “Lưu trữ — Kế hoạch phát hành trước khi hợp nhất” |
| Docs: Tổng quan, Bảng phím v1, Thao tác soạn thảo (M6), Lập chỉ mục dòng dài, Gỡ chức năng thư mục | Tài liệu tham chiếu, đối chiếu ngày 13/11. Bảng phím v1 được viết lại thành một bản đặc tả hiện hành |
| Nghiên cứu và đề xuất (01–09) | 01–08 là lịch sử (baseline 10/11); báo cáo 09 còn đề xuất P7; báo cáo 06 đã được thay bằng kế hoạch phát hành |
| Định hướng Notepad++, Performance & Latency | Còn hiệu lực; đầu trang có ghi chú những gì đã đổi từ ngày viết |
| [Lưu trữ lịch sử Guinea Note](https://app.notion.com/p/41727da1dc08811382f4dd1c28076607) | Gồm các trang không cập nhật thêm: M0–M4, kế hoạch G0–G4, trang dự án cũ 11/11, workstream độ trễ, nhật ký checkpoint 12–13/11 |

Quyết định mới được ghi trên Notion và trong repo:
- Chỉ phát hành Windows x64 và Linux x64.
- Kênh phát hành:
  - đã có: GitHub Releases và `cargo install --git`;
  - tiếp theo: winget và npm/npx (gói nền tảng không scope);
  - Homebrew hoãn; Scoop và AUR không làm.
- v0.1.1 là bản *Latest* (v0.1.0 vẫn là pre-release).
- Hộp thoại không có dấu x ở góc; Esc đóng mọi hộp thoại.

Chi tiết: [RELEASE.md](RELEASE.md), [trạng thái](IMPLEMENTATION_STATUS.md).

## Cập nhật 12/11/2026

- Notion: dự án chỉ còn **một** dòng "Guinea Note" trong Projects; workstream độ
  trễ được chuyển thành trang con, nội dung giữ nguyên. Docs liên kết: tổng quan,
  bảng phím v1, thao tác soạn thảo (M6), báo cáo dòng dài chưa lập chỉ mục.
- Chính sách xung đột phím đã chốt: giữ phím hiện có, thao tác mới theo Notepad++
  khi terminal truyền được, mỗi thao tác có phím chính portable và luôn chạy được
  qua F2 ([bảng phím](KEYBOARD_SHORTCUTS.md)).
- M6 (soạn thảo cốt lõi) và phần tùy chọn tìm kiếm Match case/Whole word, OSC 52 của
  M8 đã triển khai; M7 vẫn mở. Chi tiết commit: [trạng thái](IMPLEMENTATION_STATUS.md).

Nguồn chuẩn hiện hành:

- [Project Guinea Note](https://app.notion.com/p/41127da1dc088160b076e368c4858aad), cập nhật 06:17 UTC.
- [Kế hoạch G0–G4](https://app.notion.com/p/41427da1dc0881fbbab2fe7da87aa2fb), cập nhật 06:17 UTC.
- [Đặc tả latency](https://app.notion.com/p/41427da1dc0881309c02cf504b7c59dd).

## Quyết định được áp dụng

Tên sản phẩm là **Guinea Note**, executable đích là **`guinea`**. Repository
`cmm-cmm/GuineaNote`, Cargo package `guineanote`, crate IDs, config/preferences,
recovery paths, biến môi trường GUINEANOTE_* và Agent/MCP IPC giữ nguyên.
Không suy diễn package name còn khả dụng và không publish. Đổi executable là
hạng mục riêng với [chính sách migration](CLI_MIGRATION.md); không trộn với sửa save/text engine.
Các nghiên cứu và raw benchmark cũ giữ nguyên tên, hash và số liệu lịch sử.

Terminal/TUI vẫn là sản phẩm chính: Rust native, Ropey, Ratatui/Crossterm,
editor state một owner. Không triển khai GUI, LSP, plugin ABI hoặc paged editor
chỉ vì định hướng mới. File safety, Unicode, history và quyền Agent ưu tiên trước.

Mục tiêu tương tác: p50 ≤10 ms, p95 ≤20 ms, p99 ≤50 ms theo category/corpus/phase.
Mọi phản hồi >50 ms phải điều tra theo yêu cầu mới nhất, thay ngưỡng 100 ms cũ.
Cold End 916.326 ms còn mở; không cam kết SLA toàn cục từ một tập đo.
Các checks chạy local; GitHub Actions chưa kích hoạt theo chỉ đạo người dùng.

## Thứ tự thực hiện và trạng thái

Điều chỉnh trực tiếp mới nhất của người dùng: **không cần kiểm chứng Ubuntu/SSH
trong đợt tiếp theo; ưu tiên kiểm chứng độ trễ**. Các mục native/SSH trong roadmap
bên dưới giữ như khoảng trống evidence, không chặn đợt latency hoặc buộc chuẩn bị
môi trường remote. Xem [kế hoạch latency hiện hành](performance/INTERACTION_LATENCY_TARGETS.md).

| Gate | Đối chiếu hiện tại | Việc còn lại |
| --- | --- | --- |
| G0 | HEAD nền f2ac421; trace input-to-flush, corpus phân nhóm và raw evidence mới | Cold-session/tail mở rộng, root cause outlier lịch sử |
| G1 | Safety/recovery hiện có được giữ; native Windows probes | Linux/macOS/ARM native, SSH/tmux thật, power-loss và filesystem matrix |
| G2 | Project picker/search, palette gợi ý, goto, focus mode, mono/ANSI16 | Registry dispatcher/disabled reasons thống nhất hoàn toàn; OSC52 opt-in; lexical context liên dòng |
| G3 | ContentSnapshot/ViewState và quota đã có | DocumentId/ViewId store, editable split và paged prototype chỉ sau use case/benchmark |
| G4 | Chuẩn hóa executable guinea là task riêng | Native release matrix, checksums/SBOM/install/rollback; không tự bật CI/publish |

Không gọi cross-Clippy là chứng nhận runtime. Không đánh dấu toàn bộ gate Done
khi một phần evidence chưa có. Số 127 tests và 387 phản hồi trên Notion là checkpoint
lịch sử; số mới được ghi riêng trong status/baseline cùng hash và phạm vi.

Đính chính nghiên cứu: dependency workspace `guinea-service` đã có version 0.1.0
ở baseline; nhận xét thiếu version trong snapshot nghiên cứu 06 không đúng.

## Tiếp tục theo yêu cầu người dùng — 11/11/2026

Đã đọc trực tiếp project chính, kế hoạch G0–G4, workstream và đặc tả latency
trên Notion. Các trang vẫn ghi source fe46835; HEAD local thực tế là 3cca7bf,
chứa checkpoint ASCII mới hơn. Manifest của checkpoint khớp đủ 166 artifact.
Yêu cầu tiếp tục hiện tại thay trạng thái tạm dừng trước đó; tài liệu pause và
raw evidence cũ được giữ làm lịch sử.

Hạng mục tiếp tục: profiling observer search và phân biệt feedback/completion,
theo phần còn mở của checkpoint ASCII. Đã bổ sung legacy/corrected comparison,
trace/profiling on/off trên cùng binary, cùng kiểm tra Unicode/file bytes/Undo,
readonly và cleanup. [Báo cáo](performance/SEARCH_OBSERVER_INVESTIGATION.md)
ghi kết quả và hash của đợt này. Thay đổi còn ở working tree trên nền 3cca7bf;
không suy ra trạng thái toàn bộ G0–G4 đã Done.

Đã thêm checkpoint 11/11 trực tiếp vào project chính và
[workstream latency](https://app.notion.com/p/41427da1dc088110a64bc768bbf90ed0),
ghi rõ kết quả kiểm chứng, giới hạn và trạng thái chưa commit/push.

## Yêu cầu tiếp theo: TUI thao tác hoàn toàn bằng phím

Người dùng yêu cầu hợp nhất Find/Replace và rà soát phím cho toàn bộ giao diện,
đặc biệt quản lý/chuyển tab. Đã triển khai theo yêu cầu trực tiếp này; xem
[bảng phím](KEYBOARD_SHORTCUTS.md) và [kiểm chứng](KEYBOARD_AUDIT.md).
146 Rust tests và 12 native probes pass, gồm mouse=false và bảo vệ dirty/AI.
Không suy ra toàn bộ G2 hoặc gate phát hành đã hoàn thành.

Điều chỉnh phím trực tiếp tiếp theo: F6 thẻ trước, F7 thẻ sau, F8 Review,
F10 Settings; Alt+M mục lục để tránh trùng F10. Đã cập nhật cả dispatcher,
toolbar/F1/F2/VI–EN và native probes. Kiểm chứng mới: 147 Rust tests và 13
native probes pass; [evidence riêng](diagnostics/function-keys/summary.json).

## Chốt checkpoint theo yêu cầu commit/push

Commit bao chứa tài liệu này gom contributor guide, correction của observer,
bảng Find/Replace hợp nhất, điều hướng bàn phím và mapping cuối cùng. Các raw
report giữ nguyên trạng thái lúc đo trước commit. Source/binary hiện hành đã
đối chiếu khớp hash với checkpoint 147 Rust tests và 13 native probes; đủ 50
artifact của ba manifest mới khớp checksum. Commit hash cuối cùng được ghi trên
project và workstream Notion sau khi đối chiếu remote dev. Các gate còn mở và
giới hạn Windows/ConPTY vẫn được giữ, không đổi thành Done từ kết quả local.
