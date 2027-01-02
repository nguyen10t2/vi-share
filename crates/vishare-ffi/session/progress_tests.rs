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
    let client = Session::client(payload, "B".into()).unwrap();

    let client_thread = {
        let client = client.clone();
        std::thread::spawn(move || {
            client.connect(30).unwrap();
        })
    };
    host.accept(30).unwrap();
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

/// Hợp đồng UI: `snapshot()` trả đủ tiến độ + file đến + kết quả trong 1 lần gọi.
#[test]
fn snapshot_drives_the_whole_ui_flow() {
    let dir = std::env::temp_dir().join(format!("vishare-snapshot-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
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
    let client = Session::client(host.invitation_payload().unwrap(), "B".into()).unwrap();

    let client_thread = {
        let client = client.clone();
        std::thread::spawn(move || client.connect(30).unwrap())
    };
    host.accept(30).unwrap();
    client_thread.join().unwrap();

    let state = host.snapshot();
    assert_eq!(state.phase, SessionPhaseFfi::Paired);
    assert_eq!(state.sas, client.snapshot().sas, "SAS 2 phía phải khớp");
    assert!(state.incoming.is_none());

    let source = dir.join("snapshot.bin");
    fs::write(&source, vec![9u8; 64_000]).unwrap();
    let send_thread = {
        let client = client.clone();
        let source = source.clone();
        std::thread::spawn(move || {
            let fd = fs::File::open(&source).unwrap().into_raw_fd();
            client.request_transfer(fd, "snapshot.bin".into())
        })
    };

    // Chờ snapshot báo có file đến.
    let mut request = None;
    for _ in 0..200 {
        request = host.snapshot().incoming;
        if request.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let request = request.expect("snapshot phải báo file đến");

    let target = dir.join("out.bin");
    host.accept_transfer(
        request.file_id,
        fs::File::create(&target).unwrap().into_raw_fd(),
    )
    .unwrap();

    // Chờ snapshot báo hoàn tất (kết quả bị drain).
    let mut done = Vec::new();
    for _ in 0..200 {
        let state = host.snapshot();
        if !state.completed.is_empty() {
            done = state.completed;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].filename, "snapshot.bin");
    assert_eq!(fs::read(&target).unwrap().len(), 64_000);

    // Drain: lần snapshot sau không lặp lại kết quả cũ.
    assert!(host.snapshot().completed.is_empty());

    send_thread.join().unwrap().unwrap();
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn snapshot_clears_cancelled_incoming_request() {
    let dir = std::env::temp_dir().join(format!("vishare-snapshot-cancel-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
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
    let client = Session::client(host.invitation_payload().unwrap(), "B".into()).unwrap();
    let connect = {
        let client = client.clone();
        std::thread::spawn(move || client.connect(30).unwrap())
    };
    host.accept(30).unwrap();
    connect.join().unwrap();

    let source = dir.join("cancel.bin");
    fs::write(&source, b"data").unwrap();
    let send = {
        let client = client.clone();
        std::thread::spawn(move || {
            let fd = fs::File::open(source).unwrap().into_raw_fd();
            client.request_transfer(fd, "cancel.bin".into())
        })
    };
    let request = (0..200)
        .find_map(|_| {
            let incoming = host.snapshot().incoming;
            if incoming.is_none() {
                std::thread::sleep(Duration::from_millis(10));
            }
            incoming
        })
        .expect("pending request");
    let paired = client.paired_handle().unwrap();
    client
        .runtime
        .block_on(paired.sender.cancel(request.file_id))
        .unwrap();
    assert!(send.join().unwrap().is_err());

    let cleared = (0..200).any(|_| {
        let state = host.snapshot();
        if state
            .receive_errors
            .iter()
            .any(|error| error.file_id == request.file_id)
        {
            assert!(state.incoming.is_none());
            true
        } else {
            std::thread::sleep(Duration::from_millis(10));
            false
        }
    });
    assert!(cleared, "cancelled request must clear from snapshot");
    assert!(host.snapshot().incoming.is_none());
    host.close_session();
    client.close_session();
    fs::remove_dir_all(dir).ok();
}

#[test]
fn snapshot_tracks_simultaneous_receives_and_isolates_failure() {
    use vishare_core::protocol::{self, Msg};

    let dir = std::env::temp_dir().join(format!("vishare-multi-receive-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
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
    let accept = {
        let host = host.clone();
        std::thread::spawn(move || host.accept(30).unwrap())
    };
    let runtime = Session::runtime().unwrap();
    let (_endpoint, connection, mut send, mut recv) = runtime.block_on(async {
        let mut client = ClientSession::connect_payload(&payload, "B", Duration::from_secs(30))
            .await
            .unwrap();
        client.confirm(Duration::from_secs(30)).await.unwrap();
        client.into_transfer().unwrap()
    });
    accept.join().unwrap();

    for (id, size) in [(2, 6), (4, 5)] {
        runtime.block_on(async {
            protocol::write_message(
                &mut send,
                &Msg::TransferRequest {
                    file_id: id,
                    filename: format!("{id}.bin"),
                    size,
                },
            )
            .await
            .unwrap();
        });
        let request = (0..200)
            .find_map(|_| {
                let incoming = host.snapshot().incoming;
                if incoming.is_none() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                incoming
            })
            .expect("incoming request");
        assert_eq!(request.file_id, id);
        host.accept_transfer(
            id,
            fs::File::create(dir.join(format!("{id}.bin")))
                .unwrap()
                .into_raw_fd(),
        )
        .unwrap();
        runtime.block_on(async {
            loop {
                match protocol::read_message(&mut recv).await.unwrap() {
                    Msg::TransferQueued { .. } => continue,
                    Msg::TransferAccept { file_id } if file_id == id => break,
                    other => panic!("unexpected response: {other:?}"),
                }
            }
            protocol::write_message(
                &mut send,
                &Msg::FileMetadata {
                    file_id: id,
                    filename: format!("{id}.bin"),
                    size,
                },
            )
            .await
            .unwrap();
        });
    }
    let (first, mut second) = runtime.block_on(async {
        let mut first = connection.open_uni().await.unwrap();
        first.write_all(&2u64.to_le_bytes()).await.unwrap();
        first.write_all(b"abc").await.unwrap();
        let mut second = connection.open_uni().await.unwrap();
        second.write_all(&4u64.to_le_bytes()).await.unwrap();
        second.write_all(b"hello").await.unwrap();
        (first, second)
    });
    let observed = (0..200).any(|_| {
        let progress = host.snapshot().receive_progress;
        let first = progress.iter().find(|p| p.file_id == 2);
        let second = progress.iter().find(|p| p.file_id == 4);
        if first.is_some_and(|p| p.sent == 3 && p.total == 6)
            && second.is_some_and(|p| p.sent == 5 && p.total == 5)
        {
            true
        } else {
            std::thread::sleep(Duration::from_millis(10));
            false
        }
    });
    assert!(observed, "both receives must report independent progress");
    runtime.block_on(async {
        protocol::write_message(&mut send, &Msg::TransferCancel { file_id: 2 })
            .await
            .unwrap();
    });
    let isolated = (0..200).any(|_| {
        let state = host.snapshot();
        if state.receive_errors.iter().any(|error| error.file_id == 2) {
            assert!(state.receive_progress.iter().any(|p| p.file_id == 4));
            true
        } else {
            std::thread::sleep(Duration::from_millis(10));
            false
        }
    });
    assert!(isolated, "failure must identify only the cancelled receive");
    drop(first);
    runtime.block_on(async {
        second.finish().unwrap();
        protocol::write_message(
            &mut send,
            &Msg::FileComplete {
                file_id: 4,
                blake3: [
                    0xea, 0x8f, 0x16, 0x3d, 0xb3, 0x86, 0x82, 0x92, 0x5e, 0x44, 0x91, 0xc5, 0xe5,
                    0x8d, 0x4b, 0xb3, 0x50, 0x6e, 0xf8, 0xc1, 0x4e, 0xb7, 0x8a, 0x86, 0xe9, 0x08,
                    0xc5, 0x62, 0x4a, 0x67, 0x20, 0x0f,
                ],
            },
        )
        .await
        .unwrap();
    });
    let completed = (0..200).any(|_| {
        if host
            .snapshot()
            .completed
            .iter()
            .any(|file| file.file_id == 4)
        {
            true
        } else {
            std::thread::sleep(Duration::from_millis(10));
            false
        }
    });
    assert!(completed);
    assert_eq!(fs::read(dir.join("4.bin")).unwrap(), b"hello");
    host.close_session();
    fs::remove_dir_all(dir).ok();
}
