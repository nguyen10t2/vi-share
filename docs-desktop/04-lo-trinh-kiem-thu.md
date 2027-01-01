# Lộ trình và kiểm thử ViShare Desktop

**Trạng thái:** phạm vi MVP 1 hai peer đã được xác định; các bước kỹ thuật và MVP sau vẫn là kế hoạch, chưa xác nhận triển khai hoặc cam kết phát hành. Mọi cổng cần bằng chứng trên build và môi trường thực tế; không coi prototype hay hiện trạng core là đã đáp ứng.

## 1. Phạm vi và nguyên tắc

- Mô hình phòng máy: một nhóm LAN với một admin do người triển khai cấu hình thủ công và nhiều peer; không tự bầu admin. Chỉ admin được thêm, thu hồi thành viên và yêu cầu xem; peer chỉ dùng file/chat, không quản trị hoặc xem máy khác. Thêm thành viên cần sự chấp thuận của peer, không tự cấp quyền xem.
- Nền tảng mục tiêu là Linux và Windows; chỉ liên lạc trong LAN, không Internet hay relay. Các phân vùng không có đường LAN đến nhau không liên lạc qua app.
- Membership và ID máy lưu bền qua đóng app và reboot; danh tính máy gắn với khóa ứng dụng được bảo vệ, không dựa MAC, IP hay tên máy. Khởi động lại phải khám phá lại và xác minh danh tính; thành viên chưa tìm thấy hoặc mất kết nối hiển thị offline, không bị xóa hay coi là đã bị thu hồi. Membership không thay thế xác thực phiên hay đồng ý mới.

- Trong một LAN, mục tiêu là một admin xem đồng thời các peer. Mỗi cặp admin–peer phải ghép bằng ID và mật khẩu, hai bên đồng ý; discovery không phải xác thực. Không hiển thị hoặc truyền màn hình trước khi cặp đó được xác thực và đồng ý. Mỗi peer có thể từ chối hoặc dừng độc lập.
- Tạm thời không hỗ trợ điều khiển từ xa: admin chỉ xem, không gửi thao tác chuột/bàn phím tới peer. Không vượt màn hình khóa hoặc cơ chế bảo vệ của OS.
- Chat P2P chỉ trong phiên tạm, đúng cặp peer, không gửi offline. Đóng rồi mở lại ứng dụng làm mất lịch sử phiên/chat và phải discovery, ghép nối, đồng ý lại; không tự khôi phục quyền. Không lưu mật khẩu hay ghi nội dung chat vào log hoặc lưu trữ bền vững.
- File nhận đã lưu là dữ liệu người dùng: đóng/mở ứng dụng, kết thúc phiên hay xóa lịch sử không được xóa hoặc thay đổi file đó. File tạm chưa hoàn tất xử lý theo chính sách thông báo rõ.
- Người triển khai chịu trách nhiệm cấu hình một admin; discovery có thể bị chặn, trễ hoặc tách mạng nên không bảo đảm phát hiện mọi cấu hình sai. Khi phát hiện nhiều admin cùng nhóm, báo lỗi và dừng thao tác quản trị đến khi người triển khai xử lý thủ công; không tự bầu chọn.

## 2. Lộ trình và cổng quyết định

### MVP 1 — hai peer

1. **Nền kết nối:** kiểm tra và hoàn thiện luồng hai peer hiện có; bổ sung discovery LAN bật mặc định khi desktop app mở, chỉ tìm peer ViShare desktop đang chạy và nhìn thấy được trên LAN. Cập nhật danh sách theo sự kiện, không polling định kỳ ở tầng ứng dụng; có nút **Quét lại** để yêu cầu tìm mới. Chỉ hiển thị Online, không quảng bá trạng thái có phiên/bận; yêu cầu kết nối phải được người dùng máy nhận chấp thuận rõ ràng, không tự kết nối. Discovery không xác thực peer; Android ngoài phạm vi. Cho chọn peer để kết nối, không bắt buộc sao chép mã mời. Giữ xác thực hai bên; xử lý không tìm thấy, từ chối, peer bận và ngắt.
2. **File:** gửi một hoặc nhiều file, hỗ trợ đồng thời gửi và nhận, hiển thị tiến độ theo file; kiểm tra hủy, từ chối, lỗi và toàn vẹn.
3. **Chat realtime:** trao đổi hai chiều trong phiên hai peer; báo lỗi/ngắt rõ ràng, không lưu lịch sử sau khi đóng app.
4. **Kiểm thử:** unit/integration và loopback trên máy Linux hiện có; sau đó kiểm thử LAN trên hai máy và Linux/Windows trước khi công bố hỗ trợ. Loopback không thay thế kiểm thử thiết bị thật.

Thứ tự chi tiết có thể điều chỉnh theo phụ thuộc kỹ thuật. MVP 1 không yêu cầu admin, membership bền, nhóm nhiều peer hay xem màn hình.

### MVP sau — nhóm và xem màn hình

| Cổng đề xuất | Việc cần làm | Bằng chứng để qua cổng |
| --- | --- | --- |
| G0 — Thiết kế | Chi tiết hóa cấu hình admin thủ công, phạm vi LAN, membership bền và danh tính khóa app, phân quyền admin/peer, phiên/đồng ý, xử lý xung đột, file tạm và mô hình đe dọa. Khảo sát discovery, transport và capture trên Linux/Windows. | Ma trận quyền, giới hạn tính duy nhất và danh sách tổ hợp hỗ trợ dự kiến được sản phẩm và kỹ thuật duyệt. |
| G1 — Kết nối | Discovery, ghép từng cặp bằng ID-mật khẩu, xác thực và đồng ý hai phía, hủy và báo lỗi. | Hai máy thật vượt các ca kết nối, sai thông tin, từ chối, hủy và cô lập mạng; không cấp quyền trước xác thực/đồng ý. |
| G2 — Nhóm và phiên P2P | Admin thêm/thu hồi thành viên; lưu membership và ID máy bền, khám phá lại và hiển thị offline; chat tạm, trao đổi file và quản lý vòng đời phiên. | Chỉ admin quản trị, peer chỉ file/chat; reboot giữ membership/ID, discovery lại, lịch sử phiên/chat mất, file đã lưu nguyên vẹn; không lưu mật khẩu/log chat. |
| G3 — Xem | Nhiều luồng xem, dừng/thu hồi và xử lý OS permission; không hỗ trợ điều khiển từ xa. | Mỗi peer độc lập; xác minh không thể điều khiển từ xa; kiểm thử màn hình khóa và từng OS mục tiêu đạt. |
| G4 — Nghiệm thu | Tranh chấp admin, tải đồng thời, bảo mật, đóng gói và khả năng sử dụng. | Kết quả và giới hạn được duyệt, lỗi nghiêm trọng được xử lý hoặc chấp nhận rủi ro bằng văn bản. |

Các cổng là thứ tự đề xuất, không khẳng định chức năng đã tồn tại. Nếu chưa đạt, ghi lỗi và chạy lại hoặc xin quyết định phạm vi; không tự coi yêu cầu đã bị loại.

**Điều kiện hiện tại:** chỉ có một máy Linux. Trước mắt kiểm thử unit/integration và, khi phù hợp, hai tiến trình qua loopback để khảo sát kết nối, SAS và file; ghi rõ đây không phải kiểm thử LAN hai máy. Kiểm thử Linux nhiều máy, Windows và liên thông Linux–Windows cần thiết bị hoặc môi trường bổ sung trước khi nghiệm thu; không coi là đã đạt.

## 3. Ma trận kiểm thử và nghiệm thu

Chạy unit cho máy trạng thái và phân quyền, integration cho protocol, end-to-end trên máy thật. Ghi build, OS/phiên bản, phần cứng, mạng và kết quả từng tổ hợp; không ngoại suy giữa các OS.

| Nhóm | Kịch bản | Kết quả cần kiểm |
| --- | --- | --- |
| Membership và phân quyền | Admin thêm peer có chấp thuận, thu hồi khi online/offline; peer thử thêm, thu hồi, xem và điều khiển; kiểm tra danh tính khóa app, đổi MAC/IP, reboot từng máy, mất và khôi phục discovery. | Chỉ admin được thêm/thu hồi và yêu cầu xem; peer chỉ file/chat, không ai được điều khiển từ xa. Membership và ID máy không đổi qua reboot hay đổi MAC/IP; chưa tìm thấy thì offline, không tự xóa; thu hồi có hiệu lực theo chính sách được duyệt, không cấp quyền từ dữ liệu cũ. |
| Discovery và đăng nhập | Mở app và kiểm tra discovery tự bật; peer desktop đang chạy/đóng app, nút Quét lại, multicast bị chặn, firewall, VLAN/client isolation; người nhận chấp thuận/từ chối yêu cầu; yêu cầu tới peer đang bận; ID đúng/sai, mật khẩu đúng/sai, peer giả, hết hạn và timeout. | Chỉ peer ViShare desktop đang chạy và có đường mạng xuất hiện; danh sách cập nhật theo sự kiện, không polling định kỳ ở tầng ứng dụng; Quét lại chủ động tìm mới. Danh sách chỉ hiện Online, không lộ trạng thái phiên. Không tạo phiên nếu người nhận từ chối hoặc peer bận; không tự kết nối. Discovery không xác thực; ID/mật khẩu và chấp thuận được kiểm tra riêng; Android không thuộc phạm vi. |
| Quyền xem | Nhiều peer, từng bên đồng ý/từ chối, một peer dừng hoặc thu hồi, admin rời/ngắt. | Không có hình trước đồng ý; chỉ đúng admin nhận đúng nguồn; dừng một peer không ảnh hưởng nhầm phiên khác; không tự cấp lại quyền sau reconnect. |
| Không hỗ trợ điều khiển | Thử gửi thao tác chuột/bàn phím từ admin và peer trong và ngoài phiên xem. | Không có thao tác điều khiển từ xa nào được thực thi trên máy đích. |
| Hủy | Hủy discovery, đăng nhập, lời mời, chọn nguồn, cấp quyền, chat/file đang gửi và kết nối đang thiết lập. | Hủy kết thúc đúng thao tác, thông báo trạng thái phù hợp, không cấp quyền hoặc báo thành công sai; phiên khác không bị ảnh hưởng. |
| Màn hình khóa và OS permission | Khóa/mở khóa máy chia sẻ trong lúc xem; từ chối, thu hồi hoặc chưa cấp quyền capture; thử từng OS, portal và compositor mục tiêu. | Không vượt màn hình khóa hay quyền OS; xử lý hình theo chính sách OS, báo trạng thái rõ; không tự tiếp tục quyền ứng dụng sau khi phiên kết thúc. |
| Chat P2P | Hai chiều, nhiều cặp, sai đích, tin rỗng/quá giới hạn, ngắt khi gửi và đóng/mở ứng dụng. | Tin chỉ đến đúng peer trong phiên; trạng thái gửi/nhận có bằng chứng, không báo thành công sai; lịch sử mất sau đóng/mở, không gửi offline hoặc khôi phục ngầm. |
| File | Hai chiều, từ chối/hủy, mất mạng, thiếu dung lượng, trùng tên, đường dẫn độc hại; đóng/mở sau khi nhận. | Không ghi đè âm thầm hoặc thoát thư mục đích; không báo hoàn tất sai; file đã lưu vẫn còn nguyên, chỉ xử lý file tạm theo chính sách đã thông báo. |
| Riêng tư | Kiểm tra cấu hình, lưu trữ, file tạm và log khi thành công/lỗi/khởi động lại. | Không lưu mật khẩu; không ghi nội dung chat vào log hay lưu lịch sử chat bền vững; không lộ bí mật hoặc nội dung file/hình trong log. |
| LAN và tranh chấp | Firewall/UDP hoặc discovery bị chặn, client isolation, VLAN, đổi mạng, chia/tái nhập mạng; hai admin cấu hình nhầm rồi gặp lại. | Không vượt cô lập LAN hoặc dùng Internet/relay. Khi phát hiện nhiều admin cùng nhóm, báo lỗi và dừng thao tác quản trị để xử lý thủ công; kiểm tra cả khoảng không thể phát hiện và không tuyên bố duy nhất toàn cục. |
| Nền tảng và an toàn | Máy sạch, quyền bị thu hồi, phiên bản không tương thích, đầu vào không tin cậy và quá tải. | Lỗi rõ, giới hạn tài nguyên, UI không treo; rà soát xác thực/ủy quyền và bảo mật trước phát hành. |

## 4. Hiệu năng và giới hạn

Đo trước khi chốt ngưỡng: ghi build, OS, CPU/GPU/RAM, số peer và luồng đồng thời, độ phân giải/tần suất hình, mạng, mất gói, tải file/chat và số lần lặp. Đo độ trễ hiển thị, thời gian dừng xem, khung hình rơi, CPU/GPU/RAM, băng thông và đáp ứng UI trên tải thường, tải tối đa dự kiến và mạng suy giảm. Ghi phương pháp, phân bố và giới hạn sai số; duyệt ngưỡng sau baseline, không đặt SLA tùy tiện. Kiểm tra vượt giới hạn có báo rõ, giảm tải hoặc từ chối an toàn; công bố số peer/luồng được hỗ trợ theo kết quả thực đo.

## 5. Quyết định còn mở

- Khởi tạo và bảo vệ khóa danh tính app, khôi phục admin, mất/thay khóa và thu hồi danh tính hoặc membership, đặc biệt khi peer offline: chính sách, bằng chứng và xử lý đồng bộ còn mở; không giả định khôi phục hay thu hồi tức thời trên phân vùng không liên lạc được.
- Cơ chế xác thực và trao đổi ID-mật khẩu an toàn, thời hạn thông tin và cách xác nhận hai phía cần thiết kế và rà soát bảo mật; không dùng verifier thử nghiệm làm xác thực sản xuất.
- Cách bảo vệ cấu hình admin thủ công, phát hiện hai admin và khôi phục sau xử lý còn cần thiết kế; không thể suy ra duy nhất toàn cục chỉ từ discovery.
- Cần bên quản lý quyết định có chế độ consent hợp lệ cho máy không người ngồi hay không; hiện vẫn cần hai bên chấp thuận và đồng ý riêng cho xem, không tự accept. Mọi chế độ mới cần đặc tả và rà soát riêng trước triển khai.
- Chốt phiên bản Linux/Windows, hành vi khi khóa/mở khóa và quyền OS bị thu hồi; kiểm thử theo giới hạn thực tế của từng nền tảng.
- Chốt trạng thái giao nhận chat, xử lý file tạm/trùng tên, quy mô và ngưỡng hiệu năng sau đo; không thay đổi nguyên tắc không lưu lịch sử, mật khẩu hoặc xóa file nhận đã lưu.
