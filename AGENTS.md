# Quy tắc phát triển

## Rust và kiến trúc

- Tuân thủ Rust edition 2024 và phiên bản Rust tối thiểu được khai báo trong workspace. Ưu tiên cách viết Rust idiomatic, đơn giản và phù hợp với code hiện có.
- Tách logic nghiệp vụ khỏi UI, FFI và lời gọi hệ điều hành, mạng hoặc hệ thống file. UI xử lý hiển thị và tương tác; adapter tầng ngoài xử lý tích hợp; nghiệp vụ không phụ thuộc trực tiếp vào UI hay API hệ thống cụ thể.
- Tổ chức khai báo, kiểu dữ liệu, hằng số và cấu hình tại module có trách nhiệm phù hợp; dùng chung tại một nguồn khi thực sự được chia sẻ, tránh trùng lặp và giá trị hard-code rải rác. Không gom mọi khai báo vào một module toàn cục hoặc tạo abstraction không cần thiết.
- Thiết kế API nhỏ, rõ trách nhiệm và kiểu dữ liệu, hạn chế public không cần thiết; kiểm tra đầu vào tại ranh giới, biểu diễn lỗi tường minh và tránh phá vỡ API hiện có khi không cần thiết.
- Ưu tiên Rust an toàn. Chỉ dùng `unsafe` khi thực sự cần thiết và không có cách an toàn phù hợp; giới hạn phạm vi nhỏ nhất, ghi rõ bất biến an toàn bằng chú thích `SAFETY` và kiểm thử khi có thể.
- Bảo vệ khả năng tương thích Android: không tự ý thay đổi hợp đồng UniFFI, quyền sở hữu file descriptor, protocol hoặc hành vi hiện tại. Nếu cần thay đổi, đánh giá ảnh hưởng và kiểm thử các luồng liên quan.

## Kiểm tra sau mỗi lượt thay đổi code Rust

- Chạy `cargo fmt --all`.
- Chạy `cargo clippy --workspace --all-targets --locked -- -D warnings`; xử lý cảnh báo trong phạm vi thay đổi, không che lỗi bằng `allow` tùy tiện.
- Chạy các kiểm thử phù hợp với phạm vi thay đổi; khi ảnh hưởng core hoặc FFI, ưu tiên `cargo test --workspace --locked` và kiểm tra Android liên quan.
- Nếu không chạy được bước nào, báo rõ lệnh, nguyên nhân và rủi ro còn lại; không báo kiểm tra đã thành công khi chưa chạy.
