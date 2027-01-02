# Đặc tả nghiệp vụ ViShare Desktop

**Trạng thái:** dự thảo để thống nhất, không khẳng định tính năng đã triển khai hay cam kết phát hành. Desktop dùng Rune và core/transport QUIC; việc tái sử dụng `vishare-core`, giao thức và khả năng nền tảng cần được đánh giá.

**Quan hệ với README:** tài liệu này mô tả cả MVP 1 hai peer và các yêu cầu cho MVP sau; chi tiết phát hành còn cần chốt.

**MVP 1:** hai peer trong LAN discovery và chủ động chọn kết nối; chat realtime hai chiều; gửi một hoặc nhiều file, vừa gửi vừa nhận, có thanh tiến độ. Admin, nhóm/membership lâu dài, nhiều peer và xem màn hình thuộc MVP sau. Các use case và FR bên dưới liên quan những tính năng đó không phải tiêu chí hoàn thành MVP 1.

## 1. Mục tiêu và ranh giới

Mô hình mục tiêu là phòng máy trường học hoặc quán nét: mỗi LAN có **một admin và một nhóm cố định duy nhất** gồm các máy thành viên. Peer thường chỉ chat và gửi/nhận file với nhau; không tự tạo nhóm, thêm hay xóa thành viên, giám sát, xem hoặc điều khiển máy khác. Chỉ admin quản lý thành viên và yêu cầu xem màn hình, với các điều kiện đồng ý tại mục 2. Điều khiển chuột/bàn phím từ xa nằm ngoài phạm vi hiện tại.

P2P nghĩa là dữ liệu đi trực tiếp giữa các peer khi đường mạng LAN cho phép; admin không mặc định là server hay trung gian cho chat/file. LAN không tự bảo đảm discovery hoặc kết nối do firewall, VLAN, client isolation hay thiếu đường IP/UDP. Chỉ liên lạc trong LAN, không dùng Internet, cloud hay relay; các phân vùng không có đường LAN đến nhau không liên lạc qua app. Discovery chỉ tìm ứng viên, không chứng minh danh tính.

**Một admin cấu hình thủ công:** người triển khai chịu trách nhiệm cấu hình một admin cho nhóm; app không tự bầu admin. Nếu phát hiện nhiều admin cùng nhóm, app báo lỗi và dừng thao tác quản trị cho đến khi người triển khai xử lý thủ công. Không thể bảo đảm phát hiện mọi cấu hình sai khi mạng phân mảnh hoặc discovery bị chặn; cơ chế nhận diện xung đột và bảo vệ cấu hình cần thiết kế.

## 2. Tác nhân, quyền và vòng đời

- **Peer thường:** thiết bị thành viên có thể discovery, xác thực, chat và gửi/nhận file; không tự tạo nhóm hay quản lý thành viên. Chủ thiết bị quyết định việc chia sẻ màn hình.
- **Admin LAN:** quản lý nhóm cố định, thêm/xóa thành viên, theo dõi trạng thái và yêu cầu xem màn hình các peer. Vai trò không tự cấp quyền capture, đọc file hay xem chat riêng.
- **Hệ điều hành:** quyết định quyền mạng, file và capture tùy nền tảng; đồng ý trong app không thay thế quyền OS.

**Danh tính:** không dùng MAC làm danh tính bảo mật vì có thể bị giả mạo hoặc thay đổi do randomization. Đề xuất ID ứng dụng gắn với khóa thiết bị và được admin tin cậy; enrollment, xác minh, bảo vệ khóa và thu hồi cần thiết kế, không coi discovery hay MAC là bằng chứng tin cậy.

**Dữ liệu lâu dài và phiên ngắn hạn:** danh sách thành viên, vai trò admin và danh tính thiết bị đã được tin cậy tồn tại qua đóng app, khởi động lại và tắt máy; offline không đồng nghĩa bị xóa. Kết nối, xác thực ID-pass, chấp thuận xem và lịch sử chat là tạm thời: đóng app hoặc restart kết thúc phiên, mất lịch sử và phải discovery, xác thực, chấp thuận lại. Không lưu mật khẩu ID-pass. Không xóa danh sách thành viên hay file đã nhận hoặc được người dùng chọn lưu khi restart.

**Ranh giới đồng ý:** xác thực ID-pass, nhận file và xem màn hình là các quyết định riêng. Xác thực thành công không tự cấp quyền xem. Mỗi peer biết danh tính/ngữ cảnh admin, chọn nguồn và đồng ý cho phiên xem cụ thể; admin cũng chấp thuận xem. Peer có chỉ báo và cách dừng/thu hồi dễ tìm. Rời, ngắt hoặc kết thúc phiên làm dừng quyền và luồng liên quan; bắt đầu lại cần đồng ý mới.

## 3. Use case chi tiết

### UC-01 — Discovery, kết nối và xác thực ID-pass

**Tiền điều kiện:** các peer desktop đang chạy app và có đường LAN cho phép liên lạc. Discovery bật mặc định khi mở app; Android không thuộc phạm vi.
1. App tự tìm peer theo sự kiện mDNS, không polling định kỳ ở tầng ứng dụng; người dùng có thể bấm **Quét lại** để yêu cầu tìm mới rồi chọn peer ứng viên. Chỉ các peer ViShare desktop đang chạy và nhìn thấy được trên LAN mới xuất hiện. Tên và địa chỉ chỉ là gợi ý chưa tin cậy. Nhập địa chỉ có thể dùng để kết nối dự phòng khi discovery không tìm thấy peer, nhưng không thay thế xác thực.
2. Khi người gửi yêu cầu kết nối, máy nhận hiện thông báo để người dùng chấp nhận hoặc từ chối; không tự chấp thuận hay tự thiết lập phiên. Sau khi người nhận chấp thuận, hai bên xác thực bằng ID-pass; mỗi bên thấy danh tính/ngữ cảnh và xác nhận hoặc hủy theo quy trình sẽ thiết kế. Không lưu mật khẩu.
3. Chỉ sau khi người nhận chấp thuận, xác thực hoàn tất và hai bên xác nhận, phiên mới sẵn sàng cho các yêu cầu nghiệp vụ; quyền xem và nhận file vẫn cần sự đồng ý riêng.

**Ngoại lệ:** không tìm thấy peer, sai ID-pass, từ chối, peer đang bận, hết hạn, không tương thích hoặc mất mạng được báo rõ; không tạo phiên đã xác thực. Discovery chỉ hiển thị Online, không quảng bá trạng thái có phiên; trạng thái bận chỉ được báo khi yêu cầu kết nối bị từ chối vì peer không nhận thêm phiên. Cách cấp, trao đổi, xác minh và hết hạn ID-pass còn phải quyết định; không ghi bí mật vào lịch sử hay log.

### UC-02 — Gửi và nhận file

1. Hai peer đã xác thực; người gửi chọn file và người nhận. Mỗi người nhận thấy người gửi, tên, kích thước, chọn nhận hoặc từ chối và vị trí lưu.
2. Chỉ người đã chấp nhận mới nhận dữ liệu; hai bên thấy tiến độ và có thể hủy. Nếu gửi nhiều đích, kết quả của từng đích độc lập.
3. Chỉ báo hoàn tất sau khi ghi và kiểm tra toàn vẹn thành công; xử lý đường dẫn an toàn, không ghi đè trùng tên âm thầm.

**Ngoại lệ:** từ chối, hủy, mất mạng, thiếu quyền/dung lượng hay lỗi toàn vẹn không báo thành công. Cách xử lý file chưa hoàn tất cần được công bố; không tự xóa file người dùng đã chọn lưu khi đóng/mở lại app, kể cả file chưa hoàn tất được giữ lại. Không hứa tiếp tục truyền từ điểm dở.

### UC-03 — Chat P2P và chat nhóm

Hai peer đã xác thực chọn cuộc trò chuyện riêng và trao đổi trực tiếp khi đường mạng cho phép; admin hoặc nhóm không tự thấy chat riêng. Nếu có chat nhóm, người gửi thấy rõ đích và chỉ thành viên hiện tại được nhận; trạng thái được xác định riêng theo từng người nhận, không suy diễn đã đọc từ đã nhận.

Peer offline, rời hoặc mất mạng được báo theo trạng thái thực tế; không hứa lưu hộ offline hay gửi lại. Nội dung và lịch sử chat chỉ tồn tại trong phiên, mất khi đóng app và không khôi phục khi mở lại.

### UC-04 — Admin và nhóm peer

Mỗi LAN có một nhóm cố định duy nhất và một admin theo mục tiêu ở mục 1. Chỉ admin thêm hoặc xóa thành viên; peer không tự tạo nhóm. Việc thêm cần enrollment, xác minh danh tính và thiết lập tin cậy theo thiết kế còn mở; xác thực và chấp thuận phiên vẫn phải thực hiện theo UC-01. Giao diện admin hiển thị danh sách lâu dài và trạng thái online/offline trong phạm vi quan sát được. Thêm thành viên không tự bật màn hình hay nhận file.

Admin xóa thành viên thì thu hồi tư cách và dừng quyền, phiên và luồng liên quan theo cơ chế thu hồi cần thiết kế; không thể thu hồi dữ liệu đã nhận. Mất kết nối hoặc tắt máy chỉ chuyển trạng thái offline, không xóa thành viên. Không thể xem máy offline. Cách khôi phục và chuyển cấu hình admin còn cần thiết kế.

### UC-05 — Admin xem đồng thời nhiều peer

1. Admin chọn một hoặc nhiều peer đã xác thực và yêu cầu xem, nêu rõ danh tính và ngữ cảnh. Từng peer độc lập từ chối hoặc đồng ý, chọn nguồn và cấp quyền OS; admin cũng chấp thuận xem từng peer.
2. Chỉ luồng đủ điều kiện mới bắt đầu. Admin thấy các luồng đồng thời, mỗi ô gắn đúng danh tính và trạng thái. Peer thấy chỉ báo chia sẻ và nút dừng dễ tìm.
3. Peer dừng/thu hồi, rời hoặc mất kết nối thì ngừng capture và phát luồng tương ứng, cập nhật hai đầu; các luồng hợp lệ khác tiếp tục. Admin có thể dừng từng luồng hoặc tất cả. Kết thúc phiên/admin ngắt dừng các luồng liên quan.

Từ chối, hủy chọn nguồn, thiếu quyền OS, nguồn không khả dụng hoặc quá tải phải dừng an toàn và báo lỗi. Dữ liệu đã trên đường có thể đến trễ sau lệnh dừng; không cam kết độ trễ bằng không. Không vượt bảo vệ nội dung của OS, không ghi hình ngầm.

## 4. Trạng thái và xử lý lỗi

| Đối tượng | Trạng thái nghiệp vụ và chuyển tiếp chính |
| --- | --- |
| Peer/phiên | Discovery/chưa xác thực → kết nối → xác thực ID-pass và chờ hai bên chấp thuận → đã xác thực; sai, từ chối, hết hạn hoặc lỗi → thất bại; ngắt/đóng app → kết thúc. Mở lại phải discovery và xác thực lại. |
| Thành viên | Admin thêm qua enrollment và xác minh theo thiết kế → thành viên lâu dài; online/offline là trạng thái riêng, không làm mất tư cách. Chỉ admin xóa/thu hồi; cách phân phối và thực thi thu hồi cần thiết kế. |
| File theo từng đích | Đề nghị → chờ nhận → truyền → kiểm tra → hoàn tất; từ chối, hủy, lỗi hoặc ngắt không được báo hoàn tất. |
| Tin nhắn | Đang gửi → đã gửi/đã nhận nếu có bằng chứng; lỗi/chưa gửi/không rõ khi ngắt. Không suy diễn đã đọc. Lịch sử mất khi đóng app. |
| Xem theo từng peer | Yêu cầu → chờ hai bên đồng ý, chọn nguồn và quyền OS → đang xem → dừng; từ chối, thu hồi, lỗi hay ngắt dẫn tới không phát hoặc dừng. Xem lại cần đồng ý mới. |

Mọi thao tác chờ cần hủy hoặc timeout hữu hạn; thời hạn chưa chốt. Lỗi nêu tác vụ, đối tượng và bước xử lý khả dĩ, không lộ mật khẩu hay bí mật. Các tác vụ đồng thời có kết quả độc lập và không khóa giao diện; giới hạn tài nguyên cần đo và công bố.

## 5. Yêu cầu chức năng và tiêu chí nghiệm thu

Các ca thành công giả định nền tảng, mạng và quyền phù hợp; phạm vi phát hành chưa chốt.

| Mã | Yêu cầu và tiêu chí nghiệm thu |
| --- | --- |
| FR-NV-01 | Discovery LAN bật mặc định khi desktop app mở, chỉ tìm peer ViShare desktop đang chạy và có thể liên lạc trên LAN; danh sách cập nhật theo sự kiện, không polling định kỳ ở tầng ứng dụng. Có nút Quét lại để yêu cầu tìm mới. Discovery chỉ tìm ứng viên chưa xác thực; Android ngoài phạm vi. Sau đóng/mở app hoặc restart phải discovery lại, không khôi phục phiên cũ. Danh sách thành viên và danh tính tin cậy vẫn được giữ; nhập địa chỉ là phương án kết nối dự phòng. |
| FR-NV-02 | Yêu cầu kết nối phải được người dùng máy nhận chấp thuận rõ ràng, không tự kết nối; sau đó hai bên xác thực ID-pass và chấp thuận trước khi dùng phiên. Sai, từ chối, peer bận hoặc hết hạn không tạo phiên xác thực. Không lưu mật khẩu; xác thực không tự cấp quyền xem. |
| FR-NV-03 | Một admin được cấu hình thủ công cho nhóm LAN; chỉ admin thêm/xóa thành viên và yêu cầu xem. Peer không tự tạo nhóm. Khi phát hiện nhiều admin cùng nhóm, báo lỗi và dừng thao tác quản trị để xử lý thủ công; không tuyên bố phát hiện được mọi xung đột. |
| FR-NV-04 | File: từng người nhận chọn nhận/từ chối và nơi lưu; kiểm tra toàn vẹn, không ghi đè âm thầm, báo riêng hủy/lỗi. Đóng/mở app không xóa file người dùng chọn lưu. |
| FR-NV-05 | Chat riêng P2P đúng đối tượng, không tự lộ cho admin; lỗi/ngắt không báo đã nhận. Nếu có chat nhóm, trạng thái theo từng đích không suy diễn. |
| FR-NV-06 | Phiên và lịch sử chat ngắn hạn: đóng app hoặc restart kết thúc phiên, mất lịch sử và phải discovery, xác thực, chấp thuận lại. Danh sách thành viên, danh tính đã tin cậy và file đã nhận vẫn tồn tại. |
| FR-NV-07 | Xem độc lập: từng peer và admin đồng ý, nguồn hợp lệ và OS cho phép trước khi phát; một người từ chối không thay người khác quyết định. |
| FR-NV-08 | Admin xem đồng thời ít nhất hai peer đã đồng ý trong kiểm thử; mỗi ô đúng danh tính/trạng thái, giới hạn thực tế công bố sau đo. Dừng một luồng không tự dừng các luồng hợp lệ khác. |
| FR-NV-09 | Chỉ xem màn hình; không chuyển đầu vào chuột/bàn phím từ xa hay cấp quyền điều khiển. |
| FR-NV-10 | Lỗi quyền, mạng, phiên bản và timeout hiển thị trạng thái và bước xử lý khả dĩ; không lộ bí mật, không vượt bảo vệ OS hay ghi hình ngầm. |

## 6. Giới hạn, kiểm thử và quyết định mở

**Giới hạn:** nền tảng mục tiêu là Linux và Windows; phiên bản OS, compositor, codec, FPS, độ trễ, số peer tối đa và liên thông Android chưa chốt. Chưa xác minh hỗ trợ Windows. Âm thanh, ghi hình và điều khiển từ xa không thuộc phạm vi hiện tại. Không hoạt động qua mạng bị cô lập; quyền capture phụ thuộc nền tảng.

**Nghiệm thu MVP 1:** hai peer tìm thấy nhau trong LAN và chủ động kết nối, không bắt buộc sao chép mã mời; xác thực và đồng ý trước khi sử dụng phiên; chat realtime hai chiều; gửi một và nhiều file, vừa gửi vừa nhận, có tiến độ cho từng file. Kiểm tra từ chối, hủy, trùng tên, lỗi toàn vẹn và mất kết nối; không báo thành công sai hay xóa file đã lưu. Kiểm thử trên Linux và Windows theo môi trường thực tế, không coi loopback một máy là thay thế LAN hai máy.

**Nghiệm thu MVP sau:** kiểm thử một admin và ít nhất hai peer; chỉ admin thêm/xóa thành viên, peer không tạo nhóm; restart giữ danh sách và danh tính, admin thấy offline; xác thực lại, mất chat nhưng giữ file đã nhận. Kiểm thử enrollment, thu hồi, xung đột, hai luồng xem và đồng ý/thu hồi riêng; xác nhận không có điều khiển từ xa.

**Câu hỏi cần quyết định:**
1. Xác định ranh giới LAN; cách cấu hình, bảo vệ và chuyển admin thủ công, phát hiện xung đột và khôi phục sau khi xử lý như thế nào?
2. ID và mật khẩu được tạo, cấp, trao đổi an toàn, xác minh và hết hạn thế nào; dùng chung hay riêng từng peer/phiên, ai nhập ở đầu nào, xác nhận hai bên và chống nhầm danh tính ra sao? Thiết kế phải giữ nguyên yêu cầu không lưu mật khẩu và không tự cấp quyền.
3. Enrollment, xác minh và gắn khóa thiết bị với ID ứng dụng, thiết lập admin tin cậy, lưu trữ/bảo vệ khóa, thay thiết bị, mất khóa và thu hồi thành viên/admin được thực hiện và đồng bộ thế nào?
4. Admin offline thì quản lý nhóm và chuyển quyền thế nào; trạng thái offline được xác định ra sao, quyền riêng tư danh sách và thực thi thu hồi khi peer offline thế nào?
5. Chat nhóm, gửi file nhiều đích, xử lý file tạm/trùng tên và khả năng tiếp tục truyền có cần trong từng giai đoạn không? Không thay đổi quy tắc mất lịch sử khi đóng app hoặc giữ file người dùng chọn lưu.
6. Phiên bản Linux/Windows, môi trường Rune và capture nào được hỗ trợ; giới hạn luồng, tài nguyên và ngưỡng nghiệm thu sau đo là gì? Có cần liên thông Android và kiểm thử riêng không?
7. Ngoài phạm vi MVP 1 đã nêu, phân kỳ và tiêu chí phát hành các MVP sau ra sao? Nếu muốn quản lý không cần tương tác, cần thống nhất lại chính sách đồng ý, quyền OS và mô hình tin cậy; không mặc định tự accept hay giám sát ngầm.
