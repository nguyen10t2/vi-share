# ViShare Desktop — tổng quan

**Trạng thái:** tài liệu dự thảo; phạm vi cơ bản của MVP 1 đã được xác định bên dưới, không khẳng định đã triển khai hoặc cam kết phát hành. Phân kỳ chi tiết các MVP sau chưa được duyệt.

## Yêu cầu và ranh giới

Mô hình quán nét/phòng máy trường hướng tới một admin do người triển khai cấu hình thủ công, quản lý một nhóm trong LAN, thêm và thu hồi thành viên có danh tính lâu dài. Peer thường chỉ chat và gửi/nhận file, không quản trị, xem hay điều khiển máy khác. Desktop hướng tới Linux và Windows, dùng Rune và core/transport QUIC; chat P2P và truyền file trực tiếp phụ thuộc đường mạng, nhận file là quyết định riêng.

Admin xem đồng thời các peer sau khi từng cặp xác thực ID-pass và cả hai chấp thuận; từng phiên xem cũng cần hai bên đồng ý. Peer chọn nguồn và cấp quyền capture theo yêu cầu của OS. Desktop chỉ xem màn hình; điều khiển chuột/bàn phím từ xa nằm ngoài phạm vi hiện tại. Không ghi hình hay giám sát ngầm.

Danh sách thành viên và danh tính tin cậy được lưu bền qua restart; offline không có nghĩa bị xóa. Đóng app kết thúc phiên và mất lịch sử chat; mở lại phải discovery, xác thực và chấp thuận lại. File người dùng đã chọn lưu không bị xóa. Không dùng MAC để xác thực. Chỉ liên lạc qua LAN, không dùng Internet hay relay để nối các phân vùng. Người triển khai chịu trách nhiệm cấu hình một admin; nếu phát hiện nhiều admin cùng nhóm, app báo lỗi và dừng thao tác quản trị để xử lý thủ công. Không thể bảo đảm phát hiện mọi xung đột khi mạng bị chia cắt hoặc discovery bị chặn; xem [nghiệp vụ](01-nghiep-vu.md).

Cần bên quản lý quyết định có chế độ consent hợp lệ cho máy không người ngồi hay không; quy trình hiện tại cần người chấp thuận, không tự accept hay giám sát ngầm. Nếu có chế độ mới phải đặc tả và rà soát riêng; xem [quyết định về chia sẻ màn hình](03-chia-se-man-hinh.md#6-quyết-định-mở-trước-triển-khai).

**MVP 1 — hai peer:** khi desktop app chạy, discovery LAN bật mặc định và tìm các peer ViShare desktop khác đang chạy, có thể liên lạc trên LAN. Danh sách cập nhật theo sự kiện; người dùng có thể bấm **Quét lại** để yêu cầu tìm mới, không polling định kỳ ở tầng ứng dụng. Người dùng chọn peer và nhấn kết nối thay vì phải sao chép mã mời; chat realtime hai chiều; gửi một hoặc nhiều file, vừa gửi vừa nhận, có thanh tiến độ. Yêu cầu kết nối phải hiện thông báo ở máy nhận để người dùng chấp nhận hoặc từ chối; không tự kết nối. Phiên vẫn cần xác thực hai bên; nhận file là quyết định riêng. Danh sách discovery chỉ hiện Online, không quảng bá trạng thái đang có phiên; nếu peer bận thì báo khi yêu cầu kết nối. Discovery không xác thực peer; Android không thuộc phạm vi discovery desktop. Cần kiểm thử lỗi, từ chối, hủy và ngắt kết nối, không báo hoàn tất sai.

**MVP sau:** admin cấu hình thủ công, membership lâu dài, nhiều peer và admin xem màn hình với sự đồng ý. Đây vẫn là yêu cầu sản phẩm nhưng không chặn MVP 1. Phân kỳ chi tiết và tiêu chí phát hành tiếp theo chưa chốt. Android liên thông chưa được cam kết; Internet/NAT/relay ngoài phạm vi hiện tại.

Hiện chỉ có một máy Linux để phát triển và kiểm thử cục bộ. Có thể kiểm thử logic và hai tiến trình loopback trên máy này, nhưng không thay thế kiểm thử hai máy thật, mạng LAN thực tế hoặc Windows; các bước đó cần môi trường bổ sung trước nghiệm thu.

Hiện tại [README gốc](../README.md) mô tả Android thử nghiệm và prototype desktop: desktop có ghép nối bằng mã mời, xác nhận SAS, file và chat tạm qua phiên; discovery, nhóm và chia sẻ màn hình chưa hoàn tất. Kết quả loopback không thay thế kiểm thử trên LAN nhiều máy.

## UI desktop

Desktop dùng Rune với theme, icon vector, Inter và OpenMono từ hệ sinh thái OpenCode. `crates/vishare-desktop/src/ui/view_model.rs` giữ presentation state và chuyển user intent/backend event; các module connection/transfer/chat chỉ dựng màn hình. `vishare-core` vẫn sở hữu pairing/protocol/transfer, còn `crates/vishare-desktop/src/backend.rs` là service adapter cho network.

Chạy `cargo run --locked -p vishare-desktop`. Rune yêu cầu Rust 1.99 cho desktop; `vishare-core` và `vishare-ffi` vẫn giữ MSRV 1.88. Hiện chỉ kiểm tra runtime Linux; cần build và kiểm thử riêng trên Windows trước khi công bố hỗ trợ nền tảng.

## Mục lục

1. [Nghiệp vụ và yêu cầu nghiệm thu](01-nghiep-vu.md) — vai trò, đồng ý, nhóm, chat, file và các quyết định sản phẩm.
2. [Kiến trúc mạng](02-kien-truc-mang.md) — hiện trạng core, discovery, xác thực, phiên, protocol và liên thông Android.
3. [Chia sẻ màn hình](03-chia-se-man-hinh.md) — một admin xem nhiều thành viên, quyền, capture, transport và kiểm thử.
4. [Lộ trình và kiểm thử](04-lo-trinh-kiem-thu.md) — các cổng đề xuất, ma trận nghiệm thu, đo hiệu năng và rủi ro.
