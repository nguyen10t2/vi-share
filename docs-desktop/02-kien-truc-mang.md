# Kiến trúc mạng ViShare Desktop

**Trạng thái:** khảo sát hiện trạng và đề xuất thảo luận; không phải đặc tả đã triển khai hoặc cam kết phát hành. [README desktop](README.md) xác định MVP 1 gồm hai peer, discovery, kết nối chủ động, chat và truyền nhiều file hai chiều; admin, membership, nhiều peer và xem màn hình thuộc MVP sau. Liên thông Android chưa cam kết. Trong tài liệu: **Fact** là điều thấy trong repository; **Đề xuất** là thiết kế cần triển khai và kiểm chứng; **Chưa quyết định** không phải hợp đồng giao thức.

## 1. Hiện trạng có căn cứ

| Chủ đề | Fact trong repository |
| --- | --- |
| Sản phẩm | [README gốc](../README.md) mô tả Android thử nghiệm, Wi-Fi Direct, QR và truyền file hai chiều; không phải ứng dụng desktop LAN. [Workspace](../Cargo.toml) có `vishare-core`, `vishare-ffi` và [vishare-desktop](../crates/vishare-desktop/Cargo.toml) dùng Rune; chưa có crate `core-quic`. |
| Core | [Cargo.toml core](../crates/vishare-core/Cargo.toml) ghim Quinn 0.11.12, Rustls, Tokio và postcard. [transport/config.rs](../crates/vishare-core/transport/config.rs) có ALPN `vishare/2`, cấu hình pinned và cả cấu hình bỏ kiểm tra dùng cho thử nghiệm. [Ví dụ smoke](../crates/vishare-core/examples/quic_smoke.rs) không phải pairing an toàn cho production. |
| Pairing | [pairing/session.rs](../crates/vishare-core/pairing/session.rs) tạo endpoint, ghim fingerprint phía client theo invitation, trao đổi Hello và PairConfirm; server không yêu cầu client certificate. [pairing/qr.rs](../crates/vishare-core/pairing/qr.rs) có địa chỉ, fingerprint, sid, nonce, hạn và có thể có thông tin nhóm Wi-Fi. Tin cậy QR là điều kiện quan trọng, không suy ra xác thực hai chiều chỉ từ TLS. |
| Android/FFI | [vishare-ffi/session.rs](../crates/vishare-ffi/session.rs) có một slot `paired` mỗi Session, tự gọi `confirm` trong `connect`/`accept`; README gốc nói Android tự nhận file. API core có cơ chế quyết định nhận/từ chối, nhưng điều đó không chứng minh UX Android yêu cầu đồng ý. |
| Giao thức | [protocol/mod.rs](../crates/vishare-core/protocol/mod.rs) dùng frame độ dài u32 little-endian + postcard, tối đa 64 KiB, có pairing, transfer và chat trong phiên; chưa có đàm phán capability/version trong Hello. Có `ResumeRequest`/`ResumeAck` trong enum không chứng minh resume hoạt động. |
| File | [transfer/mod.rs](../crates/vishare-core/transfer/mod.rs) và [transfer/receiver.rs](../crates/vishare-core/transfer/receiver.rs) có control, stream dữ liệu, quyết định nhận và kiểm tra BLAKE3; sender chờ `TransferDone`. Chưa thể suy ra chính sách file tạm, không ghi đè hoặc khôi phục sau ngắt phù hợp desktop. |
| Discovery/đa peer | Workspace và dependency core hiện không cho thấy DNS-SD hay bộ quản lý nhiều peer. Quinn có thể phục vụ nhiều kết nối, nhưng Session FFI hiện không phải bằng chứng sản phẩm đa peer. |

## 2. Ranh giới kiến trúc đề xuất

```text
Rune View (layout, input, clipboard và native file picker)
    ↕ user Action / state
ViewModel thuần Rust (presentation state, validation và transitions)
    ↕ Effect / backend command
Desktop app adapter (Rune Waker, service/file adapters)
    ↕ API Rust bất đồng bộ
vishare-core được đánh giá/mở rộng (pairing, protocol, transfer)
    ↕ Quinn + Rustls + Tokio
UDP / LAN
```

**Hiện trạng:** View chỉ dựng các trang connection/transfer/chat; ViewModel không phụ thuộc Rune và xử lý Action/backend Event. App adapter chạy start/network và chuẩn bị đích nhận trên worker, đánh thức UI bằng Rune `Waker`, còn native picker và clipboard đi qua `Tx`. `vishare-core` tiếp tục sở hữu pairing/protocol/transfer; `backend.rs` điều phối service/event riêng cho desktop. Discovery, quản lý peer và UniFFI chưa được bổ sung. Rune yêu cầu Rust 1.99 cho desktop; core/FFI vẫn giữ 1.88.

Quinn cung cấp endpoint có thể vừa kết nối vừa nhận, stream tin cậy độc lập trong một kết nối; ứng dụng vẫn phải định nghĩa framing và điều phối. QUIC dùng UDP, không phải HTTP/3; không đảm bảo xuyên firewall, NAT hay kết nối khi máy đổi mạng. Giữ control và dữ liệu file tách stream, giới hạn tài nguyên và đo cạnh tranh; không hứa thông lượng hay hỗ trợ video.

## 3. Discovery LAN và fallback

**Đề xuất theo quyết định sản phẩm:** khi desktop app mở, discovery bật mặc định: bind UDP, quảng bá cổng thực tế bằng DNS-SD trên mDNS, rồi browse/resolve dịch vụ trên các interface được chọn. Chỉ tìm peer ViShare desktop đang chạy và quảng bá dịch vụ; Android không thuộc phạm vi. Browse được duy trì theo sự kiện, không polling định kỳ ở tầng ứng dụng; nút **Quét lại** chủ động gửi yêu cầu tìm mới. Khi app đóng, dừng quảng bá/browse. Danh sách chỉ thể hiện peer **Online**, không quảng bá trạng thái có phiên/bận; nếu peer không nhận thêm kết nối, chỉ báo bận khi người dùng gửi yêu cầu. Yêu cầu kết nối phải được chấp nhận rõ ràng trên máy nhận trước khi lập phiên, không tự kết nối. Bản ghi chỉ chứa dữ liệu tối thiểu không nhạy cảm; tên hiển thị, địa chỉ, TXT và fingerprint quảng bá đều là **ứng viên không xác thực**. Không đưa QR, nonce, mật khẩu hay thông tin riêng tư vào quảng bá. Xử lý TTL, sự kiện mất dịch vụ, đổi interface, IPv4/IPv6 và scope của địa chỉ link-local. Không gộp danh tính chỉ dựa vào tên/IP; phát hiện chính mình và bản ghi trùng cũng cần kiểm thử.

Chỉ phát hiện được peer mà đường mạng cho phép nhìn thấy; firewall, VLAN, guest/client isolation hoặc multicast bị chặn có thể ngăn discovery/kết nối. Khi mDNS bị chặn hoặc không tìm thấy, cho nhập IP và cổng hoặc trao đổi invitation qua kênh người dùng chọn. Fallback chỉ giải quyết địa chỉ: vẫn phải xác thực và có đường UDP thực tế; không vượt cô lập mạng, không tự quét toàn subnet. Tên service DNS-SD `_udp`, thư viện, schema TXT và interface vẫn cần kiểm chứng; chính sách bật mặc định đã được chọn.

## 4. Nhóm phòng máy, danh tính và phiên

**Mô hình đề xuất, chưa triển khai:** mỗi nhóm phòng máy có một admin quản lý danh sách thành viên; peer thường không tạo nhóm và chỉ dùng chat/file P2P, không được giám sát, xem hay điều khiển peer khác. Admin có thể yêu cầu giám sát/xem nhiều máy; chỉ thực hiện sau khi xác thực, kiểm tra quyền và được peer liên quan đồng ý trước từng yêu cầu. Điều khiển từ xa ngoài phạm vi; không có kênh lệnh chuột/phím hay quyền điều khiển. Peer có thể dừng chia sẻ bất kỳ lúc nào; thu hồi đồng ý, ngắt phiên hoặc mất kết nối dừng xem. UI thể hiện bên đang xem và cho phép dừng.

**Một admin cấu hình thủ công:** người triển khai cấu hình một admin cho nhóm; không có bầu chọn tự động. Khi phát hiện nhiều admin cùng nhóm, app báo lỗi và dừng thao tác quản trị đến khi được xử lý thủ công. Discovery không bảo đảm phát hiện xung đột, nhất là khi mạng phân mảnh; các phân vùng không có đường LAN đến nhau không liên lạc qua app, không dùng Internet hay relay để nối lại. Cách bảo vệ cấu hình và nhận diện xung đột còn cần thiết kế.

**Đăng ký và tin cậy đề xuất:**

1. Admin khởi tạo nhóm và đăng ký máy thành viên qua invitation ngắn hạn hoặc kênh trực tiếp đáng tin; hai bên xác minh fingerprint/ID qua kênh độc lập và chủ động xác nhận trước khi admin thêm thành viên. Cần xác thực hai chiều bằng giao thức và thư viện chuẩn được rà soát; discovery, tên và địa chỉ không chứng minh danh tính.
2. ID ổn định gắn với khóa công khai thiết bị, chứng minh sở hữu khóa riêng khi kết nối; khóa riêng lưu trong kho an toàn của OS/phần cứng khi có, không xuất hiện trong log hay quảng bá. MAC không phải định danh tin cậy vì có thể random hóa hoặc giả mạo; IP cũng có thể thay đổi. Chọn định dạng ID, cơ chế chứng thực và bảo vệ khóa cụ thể sau review.
3. Admin lưu bền vững danh sách nhóm, ID/khóa công khai, vai trò và trạng thái thu hồi qua tắt máy; mỗi máy lưu trust anchor admin/nhóm cần thiết để xác thực. Bảo vệ toàn vẹn và quyền truy cập dữ liệu trust bằng cơ chế OS phù hợp; lỗi hoặc mất dữ liệu trust không được âm thầm tin lại thiết bị. Không lưu lịch sử chat hay mật khẩu; quyền và consent phiên không phải dữ liệu trust bền vững.
4. Admin thu hồi thành viên hoặc khóa bị lộ, từ chối phiên mới và ngắt phiên hiện tại khi nhận được thu hồi; peer offline chỉ nhận cập nhật khi kết nối lại, nên hiệu lực thu hồi lúc offline phụ thuộc chính sách và khả năng kiểm chứng chưa chốt. Đổi máy/mất khóa cần xác minh lại ngoài băng, thu hồi khóa cũ và đăng ký khóa mới, không tự tin theo MAC hay tên. Mất dữ liệu/khóa admin cần quy trình khôi phục đã xác minh hoặc thiết lập lại nhóm và đăng ký lại; sao lưu, bảo vệ và khôi phục admin là quyết định mở, không giả định có bản sao.

**Vòng đời:** discovery lại sau restart; nếu không tìm thấy, nhập IP/cổng là fallback để tìm địa chỉ; đối chiếu khóa đã lưu để nhận diện máy đã biết và xác thực lại, không tự tin ứng viên mới hay khóa thay đổi. Mất mạng/restart kết thúc tác vụ và quyền phiên, không tự tái sử dụng consent hoặc tự resume; yêu cầu xem mới phải được đồng ý lại. Chat/file cần xác thực hai đầu, thương lượng capability và chấp thuận theo chính sách phiên; nhận file cần quyết định riêng. UI gửi command có ID phiên/tác vụ; coordinator dùng event/snapshot có thứ tự hoặc thế hệ, giới hạn hàng đợi và dọn tác vụ khi đóng.

**Server và trạng thái online:** kiến trúc P2P chỉ dùng LAN; admin không mặc nhiên là server luôn chạy. Nơi lưu và phân phối membership/thu hồi còn cần thiết kế, không dùng Internet hay relay. Khi admin offline, các máy vẫn có thể discovery và nhận diện danh tính đã lưu; hoạt động quản trị trực tiếp và yêu cầu xem từ admin đó không thực hiện được. Chat/file giữa peer có tiếp tục bằng trust đã lưu hay phải đợi admin xác nhận membership và thu hồi **chưa chốt**, không hứa hoạt động offline. Cần quyết định độ mới của chính sách và xử lý thu hồi trước khi triển khai.

## 5. Chat và file

**Đề xuất chat P2P tạm thời:** chỉ mở sau xác thực, chấp thuận phiên và capability tương ứng; nội dung và lịch sử chỉ tồn tại trong bộ nhớ phiên, không lưu bền vững và mất khi restart. Giới hạn kích thước message, dùng ID trong phiên, xử lý văn bản không tin cậy, backpressure và trạng thái gửi/nhận rõ ràng; ACK ứng dụng không chứng minh người nhận đã đọc. Không cam kết retry hay đồng bộ lịch sử.

**Đề xuất file:** sau xác thực và chấp thuận phiên, người nhận quyết định nhận/từ chối và chọn đích. Kiểm tra metadata, đường dẫn, kích thước, tránh traversal, symlink và ghi đè ngoài ý muốn; nhận vào file tạm an toàn, kiểm tra toàn vẹn trước khi đưa vào đích và báo kết quả. Khi hủy, lỗi hoặc restart chỉ dọn tài nguyên và file tạm do ứng dụng quản lý theo chính sách rõ ràng; **không xóa file người dùng đã lưu**. Chính sách va chạm và xử lý file tạm còn cần quyết định và kiểm thử.

## 6. Version và capability

**Fact:** ALPN `vishare/2` là nhãn transport hiện tại và không tương thích với bản `vishare/1`; nó không thương lượng khả năng ứng dụng, `Hello` hiện không chứa version/capability. Enum postcard hiện tại là hợp đồng wire cần giữ thận trọng: thêm/sắp xếp biến thể hoặc trường không tự bảo đảm tương thích với binary cũ.

**Đề xuất:** thiết kế bootstrap có framing và version rõ ràng, thương lượng giao của các phiên bản được hỗ trợ, sau xác thực trao đổi capability và giới hạn; tính năng chỉ bật khi cả hai hỗ trợ. Từ chối phiên bản không tương thích với lý do an toàn, bỏ qua extension không bắt buộc theo quy tắc đã đặc tả, từ chối extension bắt buộc không hiểu; không âm thầm hạ chuẩn xác thực. Định nghĩa hành vi khi capability thay đổi, message lạ, giới hạn độ dài và timeout. Khóa capability vào phiên xác thực theo thiết kế được rà soát.

**Chưa quyết định:** ALPN mới hay bootstrap riêng, schema/các mã phiên bản, quy tắc tiến hóa postcard và chế độ legacy. Không gửi cấu trúc mới vào luồng cũ rồi giả định Android cũ bỏ qua được. Cần vector wire cố định và kiểm thử chéo bản cũ/mới, kể cả từ chối an toàn.

## 7. Bảo mật phòng vệ

**Đề xuất, chưa triển khai:** coi LAN và metadata discovery là không tin cậy; tên, IP, fingerprint từ mDNS hay chỉ mã hóa TLS không xác nhận đúng người. Xác thực ID–mật khẩu cần giao thức và thư viện chuẩn đã được rà soát, gắn với danh tính và phiên; lựa chọn cụ thể, xác minh hai phía và quản lý thông tin xác thực là quyết định mở cần review độc lập. Không lưu mật khẩu, kể cả trong log, discovery hay invitation; không gửi mật khẩu rõ; không tự thiết kế mật mã hoặc giao thức xác thực. Cần chính sách chuẩn được rà soát cho lưu thông tin xác thực, chống đoán mật khẩu, phát lại, thay/thu hồi và giới hạn thử. Không dùng verifier bỏ qua kiểm tra trong production; tránh 0-RTT cho thao tác có tác dụng phụ.

Giới hạn frame, số kết nối chưa xác thực, thời gian chờ, tốc độ và dung lượng; validate mọi input và kiểm soát đường dẫn file. Từ chối/hủy phải fail closed; không tự nhận file hay hiển thị phiên đã tin cậy trước xác nhận. Không ghi log nội dung chat, file, invitation, thông tin nhóm Wi-Fi hoặc bí mật; bảo vệ dữ liệu lưu và xin quyền tối thiểu. Rà soát bảo mật độc lập và kiểm thử giả mạo peer, lặp lời mời, tràn hàng đợi, hủy và lỗi lưu trữ trước khi tuyên bố an toàn. Đây là mục tiêu phòng vệ, không phải bảo đảm chống mọi tấn công.

## 8. Tương thích Android

**Fact:** Android hiện dùng Wi-Fi Direct và QR; [README gốc](../README.md) nêu tự xác nhận SAS và tự nhận file. Core đã có QUIC và transfer dùng chung nhưng đường thiết lập, quyền, discovery và UX không tự tương thích với desktop LAN. QR có thể chứa thông tin nhóm Wi-Fi, cần xử lý như dữ liệu nhạy cảm.

**Nếu chọn liên thông Android:** chọn rõ Android có tham gia cùng LAN thông thường hay duy trì Wi-Fi Direct; kiểm tra đường đi UDP, địa chỉ và vòng đời mạng trước khi chọn discovery. Nếu dùng NSD, kiểm thử đăng ký/browse/resolve và quyền theo phiên bản Android, bao gồm thay đổi mạng và nền. Android 17 với app target API 37 có bảo vệ truy cập mạng cục bộ; cách dùng permission hoặc picker tùy luồng cần xác minh trên thiết bị. Không suy luận app hiện đã hỗ trợ LAN NSD từ API nền tảng.

Trước liên thông cần thỏa thuận bootstrap/version, ALPN, framing, xác thực hai phía và consent file. Không hạ yêu cầu desktop để âm thầm tương thích app tự xác nhận; nếu peer cũ không đáp ứng chính sách, từ chối rõ ràng. Kiểm thử hai chiều với bản Android cụ thể, cả phiên bản không tương thích, sai QR, từ chối, mất mạng và dữ liệu hỏng. Không cam kết tương thích cho tới khi đạt ma trận được công bố.

## 9. Spike và quyết định mở

| Spike | Kết quả cần đo/kiểm tra trước quyết định |
| --- | --- |
| Rune + Tokio + core | Vòng đời runtime/Waker, chuyển event về UI, hủy không treo, API core và build/đóng gói từng OS; Windows cần kiểm tra vì các module hiện dùng `std::os::fd`. |
| DNS-SD | Thư viện/adapter, `_udp`, xung đột tên, TTL, nhiều interface, IPv6 scope, sleep/wake, firewall; fallback nhập địa chỉ khi multicast bị lọc. |
| Pairing | Chọn và rà soát quy trình, thư viện chuẩn cho đăng ký khóa thiết bị và xác thực hai phía; kiểm thử sai thông tin, từ chối, giới hạn thử, thay/thu hồi và consent; không coi tự xác nhận FFI là consent. |
| Protocol | Bootstrap mới với peer cũ/mới, ALPN, phiên bản, capability, message lạ và giới hạn; vector wire và test tương thích. |
| File | Va chạm tên, symlink, rename trên filesystem khác nhau, thiếu dung lượng, hủy, mất mạng, hash sai; xác nhận ứng dụng và dọn file tạm. |
| Admin/đa peer/chat | Kiểm thử nhiều peer, consent xem và thu hồi, phân mảnh và mất phối hợp, cô lập state, backpressure, ACK, restart giữ membership, mất lịch sử/consent và discovery lại; admin offline, thu hồi và đổi máy. |
| Android | NSD/quyền, Wi-Fi Direct so với LAN, các API/target và thiết bị thật, consent và tương thích wire; không mặc định hỗ trợ. |

Linux và Windows là nền tảng mục tiêu; phiên bản OS, service type, cơ chế lưu trust và sao lưu/khôi phục admin, chính sách admin offline, giới hạn cụ thể, schema và lịch phát hành chưa chốt. Hiện chỉ có một máy Linux; loopback không thay thế kiểm thử LAN nhiều máy hoặc Windows. Đo và test theo tổ hợp môi trường thực tế trước khi công bố hỗ trợ.

## 10. Nguồn chính thống

- [Quinn: Endpoint, stream và TLS](https://docs.rs/quinn/latest/quinn/) và [Connection: đóng, stream, ACK](https://docs.rs/quinn/latest/quinn/struct.Connection.html) — đặc tính thư viện, không phải bằng chứng ứng dụng đã tích hợp desktop.
- [RFC 6762 — Multicast DNS](https://www.rfc-editor.org/info/rfc6762/), [RFC 6763 — DNS-SD](https://www.rfc-editor.org/info/rfc6763/) và [RFC 8882 — quyền riêng tư/bảo mật DNS-SD](https://www.rfc-editor.org/info/rfc8882/) — discovery và giới hạn tiết lộ dữ liệu.
- [Android NsdManager](https://developer.android.com/reference/kotlin/android/net/nsd/NsdManager.html) — đăng ký, discovery, resolve bất đồng bộ; [quyền mạng cục bộ Android](https://developer.android.com/privacy-and-security/local-network-permission) — điều kiện theo target SDK và lựa chọn picker.
- [Rune](https://github.com/anomalyco/rune) — framework UI upstream; desktop hiện ghim revision trong `crates/vishare-desktop/Cargo.toml`.
