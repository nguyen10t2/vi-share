//! Test desktop của surface FFI: ghép nối qua payload QR + transfer theo FD.
//!
//! Giả lập đúng cách Kotlin sẽ gọi: A bind socket → `detachFd`, B quét QR,
//! hai bên confirm SAS, rồi gửi/nhận file qua FD (SAF).

use std::fs::{self, File};
use std::net::UdpSocket;
use std::os::fd::IntoRawFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::*;

/// Máy B không tự parse QR: `invite_network()` phải trả đúng thông tin nhóm P2P
/// mà máy A nhúng vào payload (nếu không B không join được group).
#[test]
fn invite_network_carries_group_credentials() {
    let socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let host = Session::host_from_fd(
        socket.into_raw_fd(),
        Some("127.0.0.1".into()),
        "A".into(),
        Some("DIRECT-test-group".into()),
        Some("s3cretPass".into()),
        Some(5240),
    )
    .unwrap();

    let client = Session::client(host.invitation_payload().unwrap(), "B".into()).unwrap();
    let network = client.invite_network().expect("payload phải có ssid/pass");
    assert_eq!(network.group_ssid.as_deref(), Some("DIRECT-test-group"));
    assert_eq!(network.group_passphrase.as_deref(), Some("s3cretPass"));
    assert_eq!(network.group_band, Some(BandFfi::FiveGhz));
    // Máy A không có gì để join — không được trả về thông tin mạng.
    assert!(host.invite_network().is_none());
}

/// UI máy A cần hạn còn lại để báo "mã đã hết hạn" thay vì hiện QR chết.
#[test]
fn invitation_info_reports_remaining_ttl() {
    let socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let host = Session::host_from_fd(
        socket.into_raw_fd(),
        Some("127.0.0.1".into()),
        "A".into(),
        None,
        None,
        None,
    )
    .unwrap();
    let info = host.invitation_info().unwrap();
    assert!(
        info.payload.starts_with("vishare-pair.v1?"),
        "{}",
        info.payload
    );
    assert!(info.expires_in_secs > 0);
    assert!(info.expires_in_secs <= qr::QR_TTL.as_secs());
    // Máy B không có lời mời — phải báo lỗi, không trả rỗng.
    let client = Session::client(info.payload, "B".into()).unwrap();
    assert!(client.invitation_info().is_err());
}

/// Mã quét được phải phân loại lỗi có kiểu để UI dịch (hết hạn / lạ / hỏng).
#[test]
fn check_invitation_classifies_bad_payloads() {
    let socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let host = Session::host_from_fd(
        socket.into_raw_fd(),
        Some("127.0.0.1".into()),
        "A".into(),
        None,
        None,
        None,
    )
    .unwrap();
    let payload = host.invitation_payload().unwrap();

    assert_eq!(check_invitation(payload.clone()), Ok(()));
    assert_eq!(
        check_invitation(with_exp(&payload, 1)),
        Err(InviteErrorFfi::Expired)
    );
    assert_eq!(
        check_invitation("other-pair.v1?sid=x".into()),
        Err(InviteErrorFfi::NotVishare)
    );
    assert_eq!(
        check_invitation("vishare-pair.v1?sid=zz".into()),
        Err(InviteErrorFfi::Corrupt)
    );
}

/// Đổi `exp=` để giả lập mã đã hết hạn.
fn with_exp(payload: &str, exp: u64) -> String {
    payload
        .split('&')
        .map(|part| {
            if part.starts_with("exp=") {
                format!("exp={exp}")
            } else {
                part.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// Máy kia ngắt kết nối phải hiện ra trong snapshot — UI không được "kết nối" mãi.
#[test]
fn peer_disconnect_is_visible_in_snapshot() {
    let (host, client, dir) = paired_sessions();
    client.close_session();

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let mut phase = host.snapshot().phase;
    while phase != SessionPhaseFfi::Disconnected && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
        phase = host.snapshot().phase;
    }
    assert_eq!(phase, SessionPhaseFfi::Disconnected);

    fs::remove_dir_all(&dir).ok();
}

fn temp_dir() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "vishare-ffi-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Ghép nối 1 cặp `Session` trên loopback; trả về (máy A, máy B, thư mục tạm).
fn paired_sessions() -> (Arc<Session>, Arc<Session>, PathBuf) {
    let dir = temp_dir();
    let socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let fd = socket.into_raw_fd();
    let host =
        Session::host_from_fd(fd, Some("127.0.0.1".into()), "A".into(), None, None, None).unwrap();
    let payload = host.invitation_payload().unwrap();
    assert!(payload.starts_with("vishare-pair.v1?"), "{payload}");

    let client = Session::client(payload, "B".into()).unwrap();

    // B connect chạy trên thread khác — accept/connect tự xác nhận SAS ngầm.
    let client_thread = {
        let client = Arc::clone(&client);
        std::thread::spawn(move || {
            client.connect(30).unwrap();
        })
    };
    host.accept(30).unwrap();
    client_thread.join().unwrap();

    let sas = host.sas().unwrap();
    assert_eq!(sas, client.sas().unwrap());
    assert_eq!(sas.len(), 9, "SAS 8 chữ số + 1 dấu cách");
    assert_eq!(host.state(), SessionPhaseFfi::Paired);
    assert_eq!(client.state(), SessionPhaseFfi::Paired);
    (host, client, dir)
}

#[test]
fn pairing_via_payload_and_fd_transfer() {
    let (host, client, dir) = paired_sessions();
    let source = dir.join("source");
    let destination = dir.join("destination");
    fs::create_dir_all(&source).unwrap();
    fs::create_dir_all(&destination).unwrap();

    let bytes: Vec<u8> = (0..200_000).map(|i| (i % 251) as u8).collect();
    let file_path = source.join("hello.txt");
    fs::write(&file_path, &bytes).unwrap();

    // B gửi trên thread riêng: `request_transfer` chặn tới khi A đồng ý.
    let send_thread = {
        let client = Arc::clone(&client);
        let path = file_path.clone();
        std::thread::spawn(move || {
            let fd = File::open(&path).unwrap().into_raw_fd();
            client.request_transfer(fd, "hello.txt".into())
        })
    };

    // A nhận: chờ yêu cầu → mở FD đích → accept → chờ kết quả.
    let request = host.next_request(10).unwrap().expect("nhận được yêu cầu");
    assert_eq!(request.filename, "hello.txt");
    assert_eq!(request.size, 200_000);

    let dest_path = destination.join("hello.txt");
    let dest_fd = File::create(&dest_path).unwrap().into_raw_fd();
    host.accept_transfer(request.file_id, dest_fd).unwrap();

    let done = host.wait_result(30).unwrap().expect("transfer hoàn tất");
    assert_eq!(done.filename, "hello.txt");
    assert_eq!(done.size, 200_000);
    assert_eq!(fs::read(&dest_path).unwrap(), bytes);
    let summary = send_thread.join().unwrap().unwrap();
    assert!(summary.contains("size=200000"), "{summary}");

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn simultaneous_bidirectional_transfers_do_not_collide() {
    let (host, client, dir) = paired_sessions();
    let source_a = dir.join("from-host.bin");
    let source_b = dir.join("from-client.bin");
    fs::write(&source_a, vec![1u8; 100_000]).unwrap();
    fs::write(&source_b, vec![2u8; 100_000]).unwrap();
    let dest_a = dir.join("host-received.bin");
    let dest_b = dir.join("client-received.bin");

    let send_a = {
        let host = Arc::clone(&host);
        let path = source_a.clone();
        std::thread::spawn(move || {
            host.request_transfer(
                File::open(&path).unwrap().into_raw_fd(),
                "from-host.bin".into(),
            )
        })
    };
    let send_b = {
        let client = Arc::clone(&client);
        let path = source_b.clone();
        std::thread::spawn(move || {
            client.request_transfer(
                File::open(&path).unwrap().into_raw_fd(),
                "from-client.bin".into(),
            )
        })
    };

    let req_from_client = client.next_request(10).unwrap().expect("A gửi tới B");
    client
        .accept_transfer(
            req_from_client.file_id,
            File::create(&dest_b).unwrap().into_raw_fd(),
        )
        .unwrap();
    let req_from_host = host.next_request(10).unwrap().expect("B gửi tới A");
    host.accept_transfer(
        req_from_host.file_id,
        File::create(&dest_a).unwrap().into_raw_fd(),
    )
    .unwrap();

    send_a.join().unwrap().unwrap();
    send_b.join().unwrap().unwrap();
    client.wait_result(30).unwrap().expect("B nhận xong");
    host.wait_result(30).unwrap().expect("A nhận xong");
    assert_eq!(fs::read(&dest_a).unwrap(), fs::read(&source_b).unwrap());
    assert_eq!(fs::read(&dest_b).unwrap(), fs::read(&source_a).unwrap());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn reject_unblocks_accept_without_waiting_for_timeout() {
    let dir = temp_dir();
    let socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let host = Session::host_from_fd(
        socket.into_raw_fd(),
        Some("127.0.0.1".into()),
        "A".into(),
        None,
        None,
        None,
    )
    .unwrap();
    let accept_thread = {
        let host = Arc::clone(&host);
        std::thread::spawn(move || host.accept(60))
    };
    std::thread::sleep(Duration::from_millis(200));
    host.reject().unwrap();
    assert!(accept_thread.join().unwrap().is_err());
    assert_eq!(host.state(), SessionPhaseFfi::Closed);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn reject_transfer_reports_reason_to_sender() {
    let (host, client, dir) = paired_sessions();
    let source = dir.join("source");
    fs::create_dir_all(&source).unwrap();
    let file_path = source.join("no.txt");
    fs::write(&file_path, b"rejected").unwrap();

    let send_thread = {
        let client = Arc::clone(&client);
        let path = file_path.clone();
        std::thread::spawn(move || {
            let fd = File::open(&path).unwrap().into_raw_fd();
            client.request_transfer(fd, "no.txt".into())
        })
    };

    let request = host.next_request(10).unwrap().expect("nhận được yêu cầu");
    host.reject_transfer(request.file_id, RejectReasonFfi::Busy)
        .unwrap();

    let error = send_thread.join().unwrap().unwrap_err().to_string();
    assert!(error.contains("Busy"), "{error}");
    let outcome = host.wait_result(5).unwrap_err().to_string();
    assert!(outcome.contains("Busy"), "{outcome}");

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn close_during_accept_unblocks_the_host() {
    let dir = temp_dir();
    let socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let fd = socket.into_raw_fd();
    let host =
        Session::host_from_fd(fd, Some("127.0.0.1".into()), "A".into(), None, None, None).unwrap();

    let host_thread = {
        let host = Arc::clone(&host);
        std::thread::spawn(move || host.accept(60))
    };
    // Kịp để accept vào vòng chờ rồi mới hủy.
    std::thread::sleep(Duration::from_millis(200));
    host.close_session();
    let result = host_thread.join().unwrap();
    assert!(result.is_err(), "accept phải trả lỗi khi endpoint bị đóng");
    host.close_session();
    assert_eq!(host.state(), SessionPhaseFfi::Closed);

    fs::remove_dir_all(&dir).ok();
}
#[cfg(target_os = "linux")]
#[test]
fn unpaired_transfer_calls_close_transferred_fds() {
    use std::os::fd::IntoRawFd;

    let dir = std::env::temp_dir().join(format!("vishare-unpaired-fd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let socket = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let host = Session::host_from_fd(
        socket.into_raw_fd(),
        Some("127.0.0.1".into()),
        "host".into(),
        None,
        None,
        None,
    )
    .unwrap();
    assert!(host.request_transfer(-1, "invalid".into()).is_err());
    assert!(host.accept_transfer(1, -1).is_err());
    for (index, receive) in [false, true].into_iter().enumerate() {
        let path = dir.join(format!("fd-{index}"));
        let fd = std::fs::File::create(&path).unwrap().into_raw_fd();
        if receive {
            assert!(host.accept_transfer(1, fd).is_err());
        } else {
            assert!(host.request_transfer(fd, "file".into()).is_err());
        }
        assert_ne!(
            std::fs::read_link(format!("/proc/self/fd/{fd}")).ok(),
            Some(path)
        );
    }
    host.close_session();
    std::fs::remove_dir_all(dir).unwrap();
}
