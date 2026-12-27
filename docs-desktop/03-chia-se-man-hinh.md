# Chia sẻ màn hình trong LAN

**Trạng thái:** yêu cầu ngắn hạn và đề xuất để khảo sát, chưa triển khai, chưa cam kết phát hành, khả thi trên nền tảng hay hiệu năng. Mô hình phòng máy gồm một nhóm và một admin quản lý danh sách thành viên lâu dài; admin có thể xem đồng thời các máy thành viên online đã xác thực và đồng ý, mỗi cặp là một phiên độc lập. Peer thường không xem hay điều khiển máy khác. Không suy ra core hiện có đã hỗ trợ nhiều phiên.

## 1. Phạm vi

- Mục tiêu là một nhóm có một admin; không bảo đảm duy nhất tuyệt đối khi LAN phân mảnh hoặc discovery bị chặn. Admin lưu và quản lý danh sách thành viên bền vững qua dừng ứng dụng và khởi động lại. Danh tính thành viên ổn định, không dùng MAC, IP hay kết quả discovery để xác thực; cách cấp, xác minh, lưu và thu hồi danh tính cần thiết kế. Danh sách không đồng nghĩa máy đang online, đã xác thực kết nối hay đã đồng ý chia sẻ.
- Discovery lại sau khởi động hoặc thay đổi mạng để cập nhật trạng thái online/offline và địa chỉ; đối chiếu danh tính đã xác minh, không tự thêm thành viên chỉ vì phát hiện thấy máy. Máy offline không gửi hoặc nhận hình; admin thấy trạng thái offline, không xem ảnh cũ như trực tiếp. Chat chỉ tạm thời, không thuộc danh sách thành viên lưu lâu dài.

- Admin được ủy quyền gửi yêu cầu riêng tới từng peer, xem các luồng được chấp thuận trong cùng giao diện; peer từ chối hoặc lỗi không ngăn phiên khác. Không hứa số máy hoặc hiệu năng; giới hạn thực tế phải được đo và thông báo rõ, không âm thầm bỏ sót peer.
- Điều khiển từ xa ngoài phạm vi: không có kênh lệnh chuột/phím hay quyền điều khiển. Không tự chọn nguồn hoặc bật capture.
- Không truyền âm thanh hệ thống/micro, clipboard; không mặc định ghi âm, ghi hình, snapshot hay lưu frame. Không thiết kế giám sát ngầm. Người xem vẫn có thể dùng công cụ ngoài ứng dụng chụp/ghi; thông báo giới hạn này, không hứa ngăn được.
- Chỉ kết nối LAN, không âm thầm chuyển Internet/relay. Không tự kết nối lại hoặc khôi phục phiên sau khởi động app; sau mất kết nối cũng cần yêu cầu và đồng ý mới. Không tự vượt quyền OS, nâng quyền, mở khóa, đăng nhập, hay hứa xem secure desktop, màn hình đăng nhập hoặc UAC.

## 2. Danh tính, xác thực và đồng ý

- Vai trò admin được cấp, giới hạn và thu hồi bởi cơ chế quản trị được ủy quyền; kiểm tra phạm vi và hiệu lực khi yêu cầu và trước khi bắt đầu. Chưa quyết định cách cấp/lưu quyền. Phát hiện LAN, tên và IP không chứng minh danh tính.
- Mỗi cặp admin–peer xác thực bằng **ID/pass theo từng cặp**, không dùng một lần xác thực cho mọi peer; việc dùng thông tin riêng hay chung cho từng peer/phiên chưa quyết định. Hai bên xác nhận danh tính và **cùng nhấn accept** cho từng cặp; từ chối, đóng hộp thoại hoặc hết hạn không phải accept. ID/pass là thông tin xác thực phiên/ghép cặp, không phải thông tin đăng nhập OS; không ghi log hoặc hiển thị công khai pass. Thiết kế cụ thể về cấp, hạn, bảo vệ pass, chống thử sai/phát lại, xác minh danh tính và kênh bảo mật cần được rà soát trước triển khai; không coi hành vi tự xác nhận hiện tại là đáp ứng.
- Sau xác thực, mỗi lời mời xem nêu danh tính admin đã xác thực, mục đích do admin cung cấp, nguồn do peer chọn, phạm vi chỉ xem và cách dừng. Admin chủ động accept phiên và peer accept riêng từng yêu cầu, từng phiên. Không phát hình trước khi cả hai đồng ý, quyền hợp lệ và OS cho phép.
- Đồng ý trong app và quyền/chọn nguồn của OS là hai lớp độc lập; không lớp nào thay thế lớp kia. Chỉ xin quyền OS sau hành động có chủ đích, không dùng quyền cũ hay portal restore token để bỏ qua đồng ý mới.
- Cả hai đầu luôn phân biệt rõ đang chờ và đang xem; peer thấy nguồn, danh tính admin và nút dừng chia sẻ dễ tìm kể cả khi thu nhỏ. Giữ chỉ báo OS. Admin thấy trạng thái từng ô, không coi ảnh cũ là hình trực tiếp.

## 3. Quy trình và vòng đời

1. Hai máy tìm đường LAN; admin chọn peer, thực hiện xác thực ID/pass riêng và cả hai accept. Sai danh tính, hết hạn, thiếu quyền hay protocol không tương thích thì từ chối an toàn.
2. Admin gửi lời mời xem độc lập tới một hoặc nhiều peer. Từng peer accept hoặc từ chối, sau đó tự chọn nguồn qua cơ chế OS phù hợp; hủy chọn, thiếu quyền hoặc nguồn không hợp lệ thì không phát. Không tự mở rộng từ cửa sổ sang toàn màn hình.
3. Hai đầu thương lượng năng lực, kiểm tra lại quyền và đồng ý; khi admin sẵn sàng và capture bắt đầu, hiển thị hình đúng peer/phiên. Admin xem lưới các luồng, mở lớn hoặc đóng từng ô; peer dừng bất cứ lúc nào.
4. Khi dừng xem, ngừng capture và gửi frame, đóng tài nguyên, xóa ảnh/buffer ở ô; vô hiệu hóa phiên trước khi xử lý gói đến muộn. Gói đã gửi hoặc dữ liệu người xem đã ghi ngoài app không thể thu hồi. Mất kết nối, app thoát/khởi động lại, quyền admin/OS bị thu hồi hoặc nguồn đóng thì kết thúc an toàn; phiên mới cần xác thực/accept và chọn nguồn theo quy trình mới, không tự tiếp tục.

Mỗi cặp có trạng thái riêng: chưa yêu cầu → chờ hai bên accept → chờ chọn nguồn/quyền OS → thiết lập → đang xem. Hủy, hết hạn, lỗi hay dừng dẫn tới kết thúc. Thông điệp gắn danh tính hai đầu và phiên; kiểm tra tính mới, thứ tự và hạn. Dừng/thu hồi thắng phản hồi đến muộn; thao tác dừng lặp lại an toàn. Chi tiết đồng bộ, timeout và chống phát lại cần thiết kế và kiểm thử.

## 4. Khả thi nền tảng — hướng khảo sát, không phải cam kết hỗ trợ

| Môi trường | Capture: giới hạn cần kiểm chứng |
| --- | --- |
| Windows | Windows.Graphics.Capture và picker là hướng capture; kiểm tra phiên bản, `IsSupported`, chọn nguồn và chỉ báo [1][2]. |
| macOS | Khảo sát ScreenCaptureKit và picker theo phiên bản, quyền Screen Recording [3][4]. Kiểm tra quyền, phiên bản, sandbox và chính sách thực tế. |
| Linux Wayland | Khảo sát portal **ScreenCast** + PipeWire, phụ thuộc compositor/backend, nguồn được quảng bá và quyền người dùng [5]. Không dùng persistence/restore để bỏ qua đồng ý mới. |
| Linux X11 và môi trường khác | Chưa chọn adapter; mô hình quyền khác Wayland, không suy ra picker hay bảo vệ tương đương. Chỉ khảo sát khi đáp ứng đồng ý, chỉ báo, thu hồi và quyền OS; nếu không thì báo không khả dụng, không dùng đường vòng. |

Khóa màn hình, đổi độ phân giải, hotplug, nội dung bảo vệ, chính sách doanh nghiệp và trạng thái cửa sổ có thể làm frame đen hoặc phiên đóng. Không vượt bảo vệ nội dung hay quyền OS. Danh sách OS, phiên bản, compositor và phần cứng thực sự hỗ trợ phải dựa trên thử nghiệm.

## 5. Pipeline, tài nguyên và kiểm thử

Dự kiến mỗi peer có capture → encode → kết nối đã xác thực; admin nhận → decode → ô tương ứng. Tín hiệu phiên tách khỏi media, có giới hạn và kiểm tra quyền tại máy đích. Chưa chọn codec, adapter, transport hay khẳng định `vishare-core` đã hỗ trợ video/đa phiên. QUIC là ứng viên LAN cần đánh giá; hàng đợi có giới hạn, xử lý nghẽn và frame cũ, không âm thầm giảm bảo mật. Tổng tải nhận của admin tăng theo tổng bitrate các luồng cộng overhead; đo CPU/GPU, bộ nhớ, mạng và độ trễ trên cấu hình thực tế, không đưa cam kết số peer.

Tiêu chí nghiệm thu đề xuất, áp dụng riêng cho từng môi trường được thử:

- ID/pass sai, sai danh tính, hết hạn, từ chối một trong hai accept, phản hồi lặp/trễ hoặc sau hủy: không phát hình; không lộ pass trong log. Thu hồi quyền admin đóng phiên liên quan.
- Nhiều peer: chỉ peer đã đồng ý phát, mỗi ô đúng danh tính/nguồn; một phiên lỗi không làm lộ hình sang phiên khác. Đóng từng ô và toàn bộ giải phóng tài nguyên.
- Không có kênh lệnh chuột/phím; quyền OS bị từ chối hoặc thu hồi không được vượt qua.
- Dừng, thu hồi, ngắt mạng, khóa/ngủ hoặc thoát app: ngừng capture, không nhận frame đến muộn và không tự kết nối lại khi app khởi động.
- Hủy picker, đóng nguồn, thiếu portal, thay màn hình và secure desktop: báo trạng thái, không chọn nguồn rộng hơn. Kiểm thử chỉ báo và nút dừng dễ truy cập kể cả khi thu nhỏ.
- Kiểm tra cấu hình, mạng, filesystem và log: không mặc định âm thanh, ghi hình, clipboard hoặc lưu frame/bí mật; không fallback Internet. Đo tài nguyên và lỗi dưới tải thực tế, ghi rõ môi trường, không ngoại suy khi chưa thử.

## 6. Quyết định mở trước triển khai

**Tương thích phòng máy không người ngồi:** quy trình hiện tại yêu cầu hai bên chủ động accept ID/pass cho từng kết nối và đồng ý riêng từng phiên xem; vì vậy chưa đáp ứng phiên không có người ở máy peer. Cần xác nhận với bên quản lý có chế độ consent hợp lệ nào cho phiên không người ngồi hay không, cùng phạm vi, thời hạn, chỉ báo và cách thu hồi; nếu có phải đặc tả và rà soát riêng trước khi triển khai. Danh sách lưu lâu dài, quyền admin hay quyền OS không tự tạo consent, không cho phép giám sát bí mật hoặc tự accept, và không bảo đảm vượt giới hạn OS. Khi chưa xác nhận và thiết kế chế độ đó, giữ nguyên quy trình đồng ý hiện tại.


Cần chốt quản trị admin, cấp và bảo vệ ID/pass theo cặp, vòng đời/timeout, chống lạm dụng, đồng bộ và rà soát bảo mật; phạm vi nguồn; lựa chọn adapter, codec/transport, giới hạn tài nguyên và danh sách môi trường kiểm thử. Âm thanh, clipboard, ghi, Internet hoặc nhiều admin xem một nguồn nếu cần trong tương lai phải có đặc tả và đồng ý riêng.

## 7. Nguồn chính thống

- [1] Microsoft, Screen capture: https://learn.microsoft.com/en-us/windows/apps/develop/media-authoring-processing/screen-capture
- [2] Microsoft, GraphicsCapturePicker: https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscapturepicker
- [3] Apple, ScreenCaptureKit: https://developer.apple.com/documentation/screencapturekit
- [4] Apple, ví dụ capture: https://developer.apple.com/documentation/screencapturekit/capturing-screen-content-in-macos
- [5] XDG Desktop Portal, ScreenCast: https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html

Nguồn mô tả API và giới hạn nền tảng, không xác nhận ViShare đã tích hợp hoặc đạt hiệu năng nào.
