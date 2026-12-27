# Lộ trình và kiểm thử ViShare Desktop

**Trạng thái: yêu cầu và kế hoạch đề xuất, chưa xác nhận triển khai hoặc cam kết phát hành.** Mọi cổng cần bằng chứng trên build và môi trường thực tế; không coi prototype hay hiện trạng core là đã đáp ứng.

## 1. Phạm vi và nguyên tắc

- Mô hình phòng máy: một nhóm LAN với một admin và nhiều peer. Chỉ admin được thêm, thu hồi thành viên và yêu cầu xem; peer chỉ dùng file/chat, không quản trị hoặc xem máy khác. Thêm thành viên cần sự chấp thuận của peer, không tự cấp quyền xem.
- Membership và ID máy lưu bền qua đóng app và reboot; danh tính máy gắn với khóa ứng dụng được bảo vệ, không dựa MAC, IP hay tên máy. Khởi động lại phải khám phá lại và xác minh danh tính; thành viên chưa tìm thấy hoặc mất kết nối hiển thị offline, không bị xóa hay coi là đã bị thu hồi. Membership không thay thế xác thực phiên hay đồng ý mới.

- Trong một LAN, mục tiêu là một admin xem đồng thời các peer. Mỗi cặp admin–peer phải ghép bằng ID và mật khẩu, hai bên đồng ý; discovery không phải xác thực. Không hiển thị hoặc truyền màn hình trước khi cặp đó được xác thực và đồng ý. Mỗi peer có thể từ chối hoặc dừng độc lập.
- Tạm thời không hỗ trợ điều khiển từ xa: admin chỉ xem, không gửi thao tác chuột/bàn phím tới peer. Không vượt màn hình khóa hoặc cơ chế bảo vệ của OS.
- Chat P2P chỉ trong phiên tạm, đúng cặp peer, không gửi offline. Đóng rồi mở lại ứng dụng làm mất lịch sử phiên/chat và phải discovery, ghép nối, đồng ý lại; không tự khôi phục quyền. Không lưu mật khẩu hay ghi nội dung chat vào log hoặc lưu trữ bền vững.
- File nhận đã lưu là dữ liệu người dùng: đóng/mở ứng dụng, kết thúc phiên hay xóa lịch sử không được xóa hoặc thay đổi file đó. File tạm chưa hoàn tất xử lý theo chính sách thông báo rõ.
- Một admin là mục tiêu trong phạm vi LAN có thể quan sát/điều phối, không phải bảo đảm duy nhất tuyệt đối trên mọi phân vùng mạng: discovery có thể bị chặn, trễ hoặc tách mạng. Không tự nhận có cơ chế khóa tập trung hay đồng thuận khi chưa thiết kế và kiểm chứng. Khi phát hiện tranh chấp phải báo rõ và từ chối hoặc dừng cấp quyền mới an toàn; chính sách giải quyết cần được duyệt.

## 2. Lộ trình và cổng quyết định

| Cổng đề xuất | Việc cần làm | Bằng chứng để qua cổng |
| --- | --- | --- |
| G0 — Thiết kế | Chốt nền tảng, phạm vi LAN, membership bền và danh tính khóa app, phân quyền admin/peer, định nghĩa phiên/đồng ý, quyền xem, phạm vi không hỗ trợ điều khiển, xử lý tranh chấp admin, file tạm và mô hình đe dọa. Khảo sát discovery, transport và capture trên OS mục tiêu. | Ma trận quyền, giới hạn tính duy nhất và danh sách tổ hợp hỗ trợ dự kiến được sản phẩm và kỹ thuật duyệt. |
| G1 — Kết nối | Discovery, ghép từng cặp bằng ID-mật khẩu, xác thực và đồng ý hai phía, hủy và báo lỗi. | Hai máy thật vượt các ca kết nối, sai thông tin, từ chối, hủy và cô lập mạng; không cấp quyền trước xác thực/đồng ý. |
| G2 — Nhóm và phiên P2P | Admin thêm/thu hồi thành viên; lưu membership và ID máy bền, khám phá lại và hiển thị offline; chat tạm, trao đổi file và quản lý vòng đời phiên. | Chỉ admin quản trị, peer chỉ file/chat; reboot giữ membership/ID, discovery lại, lịch sử phiên/chat mất, file đã lưu nguyên vẹn; không lưu mật khẩu/log chat. |
| G3 — Xem | Nhiều luồng xem, dừng/thu hồi và xử lý OS permission; không hỗ trợ điều khiển từ xa. | Mỗi peer độc lập; xác minh không thể điều khiển từ xa; kiểm thử màn hình khóa và từng OS mục tiêu đạt. |
| G4 — Nghiệm thu | Tranh chấp admin, tải đồng thời, bảo mật, đóng gói và khả năng sử dụng. | Kết quả và giới hạn được duyệt, lỗi nghiêm trọng được xử lý hoặc chấp nhận rủi ro bằng văn bản. |

Các cổng là thứ tự đề xuất, không khẳng định chức năng đã tồn tại. Nếu chưa đạt, ghi lỗi và chạy lại hoặc xin quyết định phạm vi; không tự coi yêu cầu đã bị loại.

## 3. Ma trận kiểm thử và nghiệm thu

Chạy unit cho máy trạng thái và phân quyền, integration cho protocol, end-to-end trên máy thật. Ghi build, OS/phiên bản, phần cứng, mạng và kết quả từng tổ hợp; không ngoại suy giữa các OS.

| Nhóm | Kịch bản | Kết quả cần kiểm |
| --- | --- | --- |
| Membership và phân quyền | Admin thêm peer có chấp thuận, thu hồi khi online/offline; peer thử thêm, thu hồi, xem và điều khiển; kiểm tra danh tính khóa app, đổi MAC/IP, reboot từng máy, mất và khôi phục discovery. | Chỉ admin được thêm/thu hồi và yêu cầu xem; peer chỉ file/chat, không ai được điều khiển từ xa. Membership và ID máy không đổi qua reboot hay đổi MAC/IP; chưa tìm thấy thì offline, không tự xóa; thu hồi có hiệu lực theo chính sách được duyệt, không cấp quyền từ dữ liệu cũ. |
| Discovery và đăng nhập | Bật/tắt hoặc lọc discovery; ID đúng/sai, mật khẩu đúng/sai, peer giả, hết hạn, từ chối và timeout; nhiều cặp cùng lúc. | Chỉ discovery được peer có đường mạng; ID/mật khẩu và đồng ý hai phía được kiểm tra riêng cho từng cặp; lỗi rõ, không tạo phiên/quyền khi thất bại. |
| Quyền xem | Nhiều peer, từng bên đồng ý/từ chối, một peer dừng hoặc thu hồi, admin rời/ngắt. | Không có hình trước đồng ý; chỉ đúng admin nhận đúng nguồn; dừng một peer không ảnh hưởng nhầm phiên khác; không tự cấp lại quyền sau reconnect. |
| Không hỗ trợ điều khiển | Thử gửi thao tác chuột/bàn phím từ admin và peer trong và ngoài phiên xem. | Không có thao tác điều khiển từ xa nào được thực thi trên máy đích. |
| Hủy | Hủy discovery, đăng nhập, lời mời, chọn nguồn, cấp quyền, chat/file đang gửi và kết nối đang thiết lập. | Hủy kết thúc đúng thao tác, thông báo trạng thái phù hợp, không cấp quyền hoặc báo thành công sai; phiên khác không bị ảnh hưởng. |
| Màn hình khóa và OS permission | Khóa/mở khóa máy chia sẻ trong lúc xem; từ chối, thu hồi hoặc chưa cấp quyền capture; thử từng OS, portal và compositor mục tiêu. | Không vượt màn hình khóa hay quyền OS; xử lý hình theo chính sách OS, báo trạng thái rõ; không tự tiếp tục quyền ứng dụng sau khi phiên kết thúc. |
| Chat P2P | Hai chiều, nhiều cặp, sai đích, tin rỗng/quá giới hạn, ngắt khi gửi và đóng/mở ứng dụng. | Tin chỉ đến đúng peer trong phiên; trạng thái gửi/nhận có bằng chứng, không báo thành công sai; lịch sử mất sau đóng/mở, không gửi offline hoặc khôi phục ngầm. |
| File | Hai chiều, từ chối/hủy, mất mạng, thiếu dung lượng, trùng tên, đường dẫn độc hại; đóng/mở sau khi nhận. | Không ghi đè âm thầm hoặc thoát thư mục đích; không báo hoàn tất sai; file đã lưu vẫn còn nguyên, chỉ xử lý file tạm theo chính sách đã thông báo. |
| Riêng tư | Kiểm tra cấu hình, lưu trữ, file tạm và log khi thành công/lỗi/khởi động lại. | Không lưu mật khẩu; không ghi nội dung chat vào log hay lưu lịch sử chat bền vững; không lộ bí mật hoặc nội dung file/hình trong log. |
| LAN và tranh chấp | Firewall/UDP hoặc discovery bị chặn, client isolation, VLAN, đổi mạng, chia/tái nhập mạng; hai admin khởi động đồng thời hoặc ở hai phân vùng rồi gặp lại. | Không giả định cùng Wi-Fi có kết nối; lỗi rõ, không vượt cô lập LAN. Phát hiện được tranh chấp trong phạm vi quan sát thì báo và xử lý an toàn theo chính sách được duyệt; kiểm tra cả khoảng không thể phát hiện và không tuyên bố duy nhất toàn cục. |
| Nền tảng và an toàn | Máy sạch, quyền bị thu hồi, phiên bản không tương thích, đầu vào không tin cậy và quá tải. | Lỗi rõ, giới hạn tài nguyên, UI không treo; rà soát xác thực/ủy quyền và bảo mật trước phát hành. |

## 4. Hiệu năng và giới hạn

Đo trước khi chốt ngưỡng: ghi build, OS, CPU/GPU/RAM, số peer và luồng đồng thời, độ phân giải/tần suất hình, mạng, mất gói, tải file/chat và số lần lặp. Đo độ trễ hiển thị, thời gian dừng xem, khung hình rơi, CPU/GPU/RAM, băng thông và đáp ứng UI trên tải thường, tải tối đa dự kiến và mạng suy giảm. Ghi phương pháp, phân bố và giới hạn sai số; duyệt ngưỡng sau baseline, không đặt SLA tùy tiện. Kiểm tra vượt giới hạn có báo rõ, giảm tải hoặc từ chối an toàn; công bố số peer/luồng được hỗ trợ theo kết quả thực đo.

## 5. Quyết định còn mở

- Khởi tạo và bảo vệ khóa danh tính app, khôi phục admin, mất/thay khóa và thu hồi danh tính hoặc membership, đặc biệt khi peer offline: chính sách, bằng chứng và xử lý đồng bộ còn mở; không giả định khôi phục hay thu hồi tức thời trên phân vùng không liên lạc được.
- Cơ chế xác thực và trao đổi ID-mật khẩu an toàn, thời hạn thông tin và cách xác nhận hai phía cần thiết kế và rà soát bảo mật; không dùng verifier thử nghiệm làm xác thực sản xuất.
- Cơ chế phát hiện/giải quyết hai admin, phạm vi LAN và hành vi khi mạng phân vùng cần duyệt; không thể suy ra duy nhất toàn cục chỉ từ discovery.
- Cần bên quản lý quyết định có chế độ consent hợp lệ cho máy không người ngồi hay không; hiện vẫn cần hai bên chấp thuận và đồng ý riêng cho xem, không tự accept. Mọi chế độ mới cần đặc tả và rà soát riêng trước triển khai.
- Chốt danh sách OS/phiên bản, hành vi khi khóa/mở khóa và quyền OS bị thu hồi; kiểm thử theo giới hạn thực tế của từng nền tảng.
- Chốt trạng thái giao nhận chat, xử lý file tạm/trùng tên, quy mô và ngưỡng hiệu năng sau đo; không thay đổi nguyên tắc không lưu lịch sử, mật khẩu hoặc xóa file nhận đã lưu.
