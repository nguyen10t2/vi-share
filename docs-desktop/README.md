# ViShare Desktop — tổng quan

**Trạng thái:** tài liệu dự thảo; phạm vi cơ bản của MVP 1 đã được xác định bên dưới, không khẳng định đã triển khai hoặc cam kết phát hành. Phân kỳ chi tiết các MVP sau chưa được duyệt.

## Yêu cầu và ranh giới

Mô hình quán nét/phòng máy trường hướng tới một admin do người triển khai cấu hình thủ công, quản lý một nhóm trong LAN, thêm và thu hồi thành viên có danh tính lâu dài. Peer thường chỉ chat và gửi/nhận file, không quản trị, xem hay điều khiển máy khác. Desktop hướng tới Linux và Windows, dùng GPUI và core/transport QUIC; chat P2P và truyền file trực tiếp phụ thuộc đường mạng, nhận file là quyết định riêng.

Admin xem đồng thời các peer sau khi từng cặp xác thực ID-pass và cả hai chấp thuận; từng phiên xem cũng cần hai bên đồng ý. Peer chọn nguồn và cấp quyền capture theo yêu cầu của OS. Desktop chỉ xem màn hình; điều khiển chuột/bàn phím từ xa nằm ngoài phạm vi hiện tại. Không ghi hình hay giám sát ngầm.

Danh sách thành viên và danh tính tin cậy được lưu bền qua restart; offline không có nghĩa bị xóa. Đóng app kết thúc phiên và mất lịch sử chat; mở lại phải discovery, xác thực và chấp thuận lại. File người dùng đã chọn lưu không bị xóa. Không dùng MAC để xác thực. Chỉ liên lạc qua LAN, không dùng Internet hay relay để nối các phân vùng. Người triển khai chịu trách nhiệm cấu hình một admin; nếu phát hiện nhiều admin cùng nhóm, app báo lỗi và dừng thao tác quản trị để xử lý thủ công. Không thể bảo đảm phát hiện mọi xung đột khi mạng bị chia cắt hoặc discovery bị chặn; xem [nghiệp vụ](01-nghiep-vu.md).

Cần bên quản lý quyết định có chế độ consent hợp lệ cho máy không người ngồi hay không; quy trình hiện tại cần người chấp thuận, không tự accept hay giám sát ngầm. Nếu có chế độ mới phải đặc tả và rà soát riêng; xem [quyết định về chia sẻ màn hình](03-chia-se-man-hinh.md#6-quyết-định-mở-trước-triển-khai).

**MVP 1 — hai peer:** discovery tìm peer trong LAN, người dùng chọn peer và nhấn kết nối thay vì phải sao chép mã mời; chat realtime hai chiều; gửi một hoặc nhiều file, vừa gửi vừa nhận, có thanh tiến độ. Kết nối vẫn cần xác thực và hai bên chấp thuận; nhận file là quyết định riêng. Cần kiểm thử lỗi, từ chối, hủy và ngắt kết nối, không báo hoàn tất sai.

**MVP sau:** admin cấu hình thủ công, membership lâu dài, nhiều peer và admin xem màn hình với sự đồng ý. Đây vẫn là yêu cầu sản phẩm nhưng không chặn MVP 1. Phân kỳ chi tiết và tiêu chí phát hành tiếp theo chưa chốt. Android liên thông chưa được cam kết; Internet/NAT/relay ngoài phạm vi hiện tại.

Hiện chỉ có một máy Linux để phát triển và kiểm thử cục bộ. Có thể kiểm thử logic và hai tiến trình loopback trên máy này, nhưng không thay thế kiểm thử hai máy thật, mạng LAN thực tế hoặc Windows; các bước đó cần môi trường bổ sung trước nghiệm thu.

Hiện tại [README gốc](../README.md) mô tả ứng dụng Android thử nghiệm truyền file giữa hai thiết bị; không suy ra desktop, chat, nhóm hay chia sẻ màn hình đã có. `vishare-core` có QUIC và truyền file, nhưng khả năng tái sử dụng và bảo mật cho desktop cần được đánh giá.

## Đo điều hướng desktop

Chạy `RUST_LOG=vishare_desktop::navigation_timing=debug cargo run --locked -p vishare-desktop` rồi nhấn giữa hai tab. Log chỉ gồm tên tab cố định, hướng và thời gian microsecond; không ghi nội dung giao diện. Nhấn tab đang chọn không tạo phép đo; nếu nhiều lần nhấn xảy ra trước render, chỉ lần cuối được giữ.

`click_to_render_end_us` đo từ đầu xử lý click đến cuối `Desktop::render`; `render_method_us` chỉ đo phần xây dựng cây element trong phương thức đó, không bao gồm layout, paint, GPU hay trình bày lên màn hình. `click_to_next_frame_callback_us` đo đến callback của lần yêu cầu frame tiếp theo sau render; GPUI gọi callback trước khi vẽ frame tiếp theo. Đây không phải thời điểm pixel xuất hiện, cũng không đảm bảo callback sẽ chạy nếu không có frame tiếp theo hoặc cửa sổ đóng. Không dùng số này làm thời gian hiển thị thực tế.

## Mục lục

1. [Nghiệp vụ và yêu cầu nghiệm thu](01-nghiep-vu.md) — vai trò, đồng ý, nhóm, chat, file và các quyết định sản phẩm.
2. [Kiến trúc mạng](02-kien-truc-mang.md) — hiện trạng core, discovery, xác thực, phiên, protocol và liên thông Android.
3. [Chia sẻ màn hình](03-chia-se-man-hinh.md) — một admin xem nhiều thành viên, quyền, capture, transport và kiểm thử.
4. [Lộ trình và kiểm thử](04-lo-trinh-kiem-thu.md) — các cổng đề xuất, ma trận nghiệm thu, đo hiệu năng và rủi ro.
