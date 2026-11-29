//! Test FFI progress realtime: poll qua [Session::progress] trong lúc transfer FD.

use std::fs;
use std::net::UdpSocket;
use std::os::fd::IntoRawFd;
use std::time::Duration;

use super::*;

#[test]
fn progress_reports_bytes_during_transfer() {
    let dir = std::env::temp_dir().join(format!("vishare-progress-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let host = Session::host_from_fd(socket.into_raw_fd(), Some("127.0.0.1".into()), "A".into()).unwrap();
    let payload = host.invitation_payload().unwrap();
    let client = Session::client(payload, "B".into()).unwrap();

    let client_thread = {
        let client = client.clone();
        std::thread::spawn(move || {
            client.connect(30).unwrap();
            client.confirm(30).unwrap();
        })
    };
    host.accept(30).unwrap();
    host.confirm(30).unwrap();
    client_thread.join().unwrap();

    let source = dir.join("source.bin");
    fs::write(&source, vec![7u8; 2_000_000]).unwrap();

    let send_thread = {
        let client = client.clone();
        let source = source.clone();
        std::thread::spawn(move || {
            let fd = fs::File::open(&source).unwrap().into_raw_fd();
            client.request_transfer(fd, "source.bin".into())
        })
    };

    let request = host.next_request(10).unwrap().unwrap();
    let target = dir.join("target.bin");
    let fd = fs::File::create(&target).unwrap().into_raw_fd();
    host.accept_transfer(request.file_id, fd).unwrap();

    // Poll progress ngay sau accept — phải thấy tổng size và số byte tăng dần.
    let mut peak = 0;
    for _ in 0..50 {
        let progress = client.progress().unwrap();
        assert_eq!(progress.filename, "source.bin");
        assert_eq!(progress.total, 2_000_000);
        peak = peak.max(progress.sent);
        if peak >= 2_000_000 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(peak > 0, "phải thấy ít nhất 1 chunk đã gửi, peak={peak}");

    send_thread.join().unwrap().unwrap();
    host.wait_result(30).unwrap().unwrap();
    fs::remove_dir_all(&dir).ok();
}
