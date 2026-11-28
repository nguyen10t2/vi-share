//! Test transfer engine (`docs/todos/phase-3-transfer.md` §2–4).

use std::collections::HashMap;
use std::fs::{self, File};
use std::net::UdpSocket;
use std::os::fd::IntoRawFd;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use quinn::{Connection, Endpoint, EndpointConfig, TokioRuntime};

use super::*;
use crate::identity::EphemeralIdentity;
use crate::protocol::{Msg, RejectReason};
use crate::transport::config::{self, SERVER_NAME};

struct Pair {
    _client_endpoint: Endpoint,
    _server_endpoint: Endpoint,
    client: Connection,
    server: Connection,
}

async fn connected() -> Pair {
    let identity = EphemeralIdentity::generate(Some("127.0.0.1".parse().unwrap())).unwrap();
    let server_socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let server_addr = server_socket.local_addr().unwrap();
    let server_endpoint = Endpoint::new(
        EndpointConfig::default(),
        Some(config::server_config_for(&identity).unwrap()),
        server_socket,
        Arc::new(TokioRuntime),
    )
    .unwrap();

    let client_socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let mut client_endpoint = Endpoint::new(
        EndpointConfig::default(),
        None,
        client_socket,
        Arc::new(TokioRuntime),
    )
    .unwrap();
    client_endpoint
        .set_default_client_config(config::client_config_pinned(identity.fingerprint()).unwrap());

    let (client, server) = tokio::join!(
        client_endpoint.connect(server_addr, SERVER_NAME).unwrap(),
        async {
            server_endpoint
                .accept()
                .await
                .expect("server accept")
                .await
                .expect("server handshake")
        }
    );
    Pair {
        _client_endpoint: client_endpoint,
        _server_endpoint: server_endpoint,
        client: client.unwrap(),
        server,
    }
}

async fn control_pair() -> (Pair, Arc<Control>, Arc<Control>) {
    let pair = connected().await;
    let (mut send, recv) = pair.client.open_bi().await.unwrap();
    // accept_bi chỉ hoàn tất khi peer đã ghi byte đầu (giống HELLO của pairing).
    protocol::write_message(&mut send, &Msg::PairConfirm)
        .await
        .unwrap();
    let (server_send, server_recv) = pair.server.accept_bi().await.unwrap();
    (
        pair,
        Control::spawn(send, recv),
        Control::spawn(server_send, server_recv),
    )
}

fn temp_dir() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "vishare-transfer-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    path
}

#[tokio::test]
async fn transfers_zero_one_and_one_megabyte_files() {
    let source = temp_dir();
    let destination = temp_dir();
    let (pair, client_control, server_control) = control_pair().await;
    let sender = Sender::new(pair.client.clone(), client_control);
    let dest = destination.clone();
    let receiver = Receiver::start(pair.server.clone(), server_control, move |incoming| {
        Decision::Accept(Target::Path(dest.join(&incoming.filename)))
    });

    let cases: [(&str, Vec<u8>); 3] = [
        ("empty.bin", Vec::new()),
        ("one.bin", vec![0x42]),
        (
            "mega.bin",
            (0..1024 * 1024).map(|i| (i % 251) as u8).collect(),
        ),
    ];

    for (index, (name, bytes)) in cases.iter().enumerate() {
        let path = write_file(&source, name, bytes);
        let sent = sender.send_file(index as u64, &path).await.unwrap();
        let received = receiver
            .next(Duration::from_secs(10))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(sent, received);
        assert_eq!(received.size, bytes.len() as u64);
        assert_eq!(fs::read(destination.join(name)).unwrap(), *bytes);
    }

    fs::remove_dir_all(source).ok();
    fs::remove_dir_all(destination).ok();
}

#[tokio::test]
async fn concurrent_transfers_do_not_mix() {
    let source = temp_dir();
    let destination = temp_dir();
    let (pair, client_control, server_control) = control_pair().await;
    let sender = Sender::new(pair.client.clone(), client_control);
    let dest = destination.clone();
    let receiver = Receiver::start(pair.server.clone(), server_control, move |incoming| {
        Decision::Accept(Target::Path(dest.join(&incoming.filename)))
    });

    let mut paths = Vec::new();
    for index in 0..3u8 {
        let bytes: Vec<u8> = (0..256 * 1024)
            .map(|i| (i as u8).wrapping_add(index))
            .collect();
        paths.push(write_file(&source, &format!("file-{index}.bin"), &bytes));
    }

    let (a, b, c) = tokio::join!(
        sender.send_file(1, &paths[0]),
        sender.send_file(2, &paths[1]),
        sender.send_file(3, &paths[2]),
    );
    for result in [a, b, c] {
        result.unwrap();
    }

    let mut completed = HashMap::new();
    for _ in 0..3 {
        let done = receiver
            .next(Duration::from_secs(10))
            .await
            .unwrap()
            .unwrap();
        completed.insert(done.file_id, done);
    }
    for (index, path) in paths.iter().enumerate() {
        let name = format!("file-{index}.bin");
        assert!(completed.contains_key(&(index as u64 + 1)));
        assert_eq!(
            fs::read(destination.join(name)).unwrap(),
            fs::read(path).unwrap()
        );
    }

    fs::remove_dir_all(source).ok();
    fs::remove_dir_all(destination).ok();
}

#[tokio::test]
async fn reject_writes_no_bytes() {
    let source = temp_dir();
    let destination = temp_dir();
    let (pair, client_control, server_control) = control_pair().await;
    let sender = Sender::new(pair.client.clone(), client_control);
    let dest = destination.clone();
    let _receiver = Receiver::start(pair.server.clone(), server_control, move |_| {
        Decision::Reject(RejectReason::Declined)
    });

    let path = write_file(&source, "rejected.bin", &[7u8; 4096]);
    let error = sender.send_file(1, &path).await.unwrap_err();
    assert!(matches!(
        error,
        TransferError::Rejected(RejectReason::Declined)
    ));
    assert!(!dest.join("rejected.bin").exists());

    fs::remove_dir_all(source).ok();
    fs::remove_dir_all(destination).ok();
}

#[tokio::test]
async fn cancel_flag_is_set_from_control_message() {
    let (_pair, client_control, server_control) = control_pair().await;
    let flag = client_control.register_cancel(9);
    server_control
        .send(&Msg::TransferCancel { file_id: 9 })
        .await
        .unwrap();

    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(flag.load(Ordering::Relaxed));
}

#[tokio::test]
async fn wrong_digest_is_reported() {
    let destination = temp_dir();
    let (pair, client_control, server_control) = control_pair().await;
    let dest = destination.clone();
    let receiver = Receiver::start(pair.server.clone(), server_control, move |incoming| {
        Decision::Accept(Target::Path(dest.join(&incoming.filename)))
    });

    let file_id = 5u64;
    let mut responses = client_control.register(file_id);
    client_control
        .send(&Msg::TransferRequest {
            file_id,
            filename: "bad.bin".into(),
            size: 3,
            blake3: [0u8; 32],
        })
        .await
        .unwrap();
    assert!(matches!(
        responses.recv().await,
        Some(Msg::TransferAccept { .. })
    ));

    client_control
        .send(&Msg::FileMetadata {
            file_id,
            filename: "bad.bin".into(),
            size: 3,
            blake3: [0u8; 32],
        })
        .await
        .unwrap();

    let mut send = pair.client.open_uni().await.unwrap();
    send.write_all(&file_id.to_le_bytes()).await.unwrap();
    send.write_all(b"abc").await.unwrap();
    send.finish().unwrap();
    client_control
        .send(&Msg::FileComplete {
            file_id,
            blake3: [0u8; 32],
        })
        .await
        .unwrap();

    assert!(matches!(
        receiver.next(Duration::from_secs(10)).await.unwrap(),
        Err(TransferError::DigestMismatch)
    ));

    fs::remove_dir_all(destination).ok();
}

#[tokio::test]
#[ignore = "nặng: file 1 GiB, chạy nightly"]
async fn transfers_one_gigabyte() {
    let source = temp_dir();
    let destination = temp_dir();
    let path = source.join("big.bin");
    let file = File::create(&path).unwrap();
    file.set_len(1024 * 1024 * 1024).unwrap();
    drop(file);

    let (pair, client_control, server_control) = control_pair().await;
    let sender = Sender::new(pair.client.clone(), client_control);
    let dest = destination.clone();
    let receiver = Receiver::start(pair.server.clone(), server_control, move |incoming| {
        Decision::Accept(Target::Path(dest.join(&incoming.filename)))
    });

    let sent = sender.send_file(1, &path).await.unwrap();
    let received = receiver
        .next(Duration::from_secs(10))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sent.blake3, received.blake3);
    assert_eq!(received.size, 1024 * 1024 * 1024);

    fs::remove_dir_all(source).ok();
    fs::remove_dir_all(destination).ok();
}

#[tokio::test]
async fn transfers_via_file_descriptors() {
    let source = temp_dir();
    let destination = temp_dir();
    let (pair, client_control, server_control) = control_pair().await;
    let sender = Sender::new(pair.client.clone(), client_control);

    let bytes: Vec<u8> = (0..256 * 1024).map(|i| (i % 251) as u8).collect();
    let source_path = write_file(&source, "fd.bin", &bytes);
    let dest_path = destination.join("fd-out.bin");

    // Giả lập Kotlin: mở FD rồi detach (quyền sở hữu sang Rust).
    let source_fd = File::open(&source_path).unwrap().into_raw_fd();
    let dest_fd = File::create(&dest_path).unwrap().into_raw_fd();

    let receiver = Receiver::start(pair.server.clone(), server_control, move |_| {
        Decision::Accept(Target::Fd(dest_fd))
    });

    let sent = sender.send_file_fd(1, source_fd, "fd.bin").await.unwrap();
    let received = receiver
        .next(Duration::from_secs(10))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sent.blake3, received.blake3);
    assert_eq!(fs::read(&dest_path).unwrap(), bytes);

    fs::remove_dir_all(source).ok();
    fs::remove_dir_all(destination).ok();
}

#[tokio::test]
async fn deferred_decision_asks_user_then_accepts() {
    let source = temp_dir();
    let destination = temp_dir();
    let (pair, client_control, server_control) = control_pair().await;
    let sender = Sender::new(pair.client.clone(), client_control);
    let dest = destination.clone();
    let receiver = Receiver::start(pair.server.clone(), server_control, move |_| Decision::Ask);

    let path = write_file(&source, "ask.bin", b"asked");
    let send_task = tokio::spawn(async move { sender.send_file(1, &path).await });

    let request = receiver
        .next_request(Duration::from_secs(5))
        .await
        .expect("request đẩy ra cho người dùng");
    assert_eq!(request.filename, "ask.bin");
    assert_eq!(request.size, 5);
    receiver
        .accept(request.file_id, Target::Path(dest.join("ask.bin")))
        .unwrap();

    send_task.await.unwrap().unwrap();
    let done = receiver
        .next(Duration::from_secs(10))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(done.file_id, 1);
    assert_eq!(fs::read(destination.join("ask.bin")).unwrap(), b"asked");

    fs::remove_dir_all(source).ok();
    fs::remove_dir_all(destination).ok();
}

#[tokio::test]
async fn deferred_reject_reports_reason_to_sender() {
    let source = temp_dir();
    let destination = temp_dir();
    let (pair, client_control, server_control) = control_pair().await;
    let sender = Sender::new(pair.client.clone(), client_control);
    let receiver = Receiver::start(pair.server.clone(), server_control, move |_| Decision::Ask);

    let path = write_file(&source, "busy.bin", b"busy");
    let send_task = tokio::spawn(async move { sender.send_file(1, &path).await });

    let request = receiver.next_request(Duration::from_secs(5)).await.unwrap();
    receiver
        .reject(request.file_id, RejectReason::Busy)
        .unwrap();

    let error = send_task.await.unwrap().unwrap_err();
    assert!(matches!(error, TransferError::Rejected(RejectReason::Busy)));
    let outcome = receiver
        .next(Duration::from_secs(10))
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(
        outcome,
        TransferError::Rejected(RejectReason::Busy)
    ));
    assert!(!destination.join("busy.bin").exists());

    fs::remove_dir_all(source).ok();
    fs::remove_dir_all(destination).ok();
}

#[tokio::test]
#[ignore = "chờ RESPONSE_TIMEOUT 30s vì sender không bao giờ được TransferAccept"]
async fn answer_timeout_fails_the_transfer() {
    let source = temp_dir();
    let destination = temp_dir();
    let (pair, client_control, server_control) = control_pair().await;
    let sender = Sender::new(pair.client.clone(), client_control);
    let receiver = Receiver::start(pair.server.clone(), server_control, move |_| Decision::Ask);

    let path = write_file(&source, "wait.bin", b"wait");
    let send_task = tokio::spawn(async move { sender.send_file(1, &path).await });

    let request = receiver.next_request(Duration::from_secs(5)).await.unwrap();
    // Không trả lời → resolve() trả lỗi Closed ngay khi Receiver bị drop.
    drop(receiver);
    let error = send_task.await.unwrap();
    assert!(matches!(
        error,
        Err(TransferError::Rejected(_))
            | Err(TransferError::Closed)
            | Err(TransferError::Timeout(_))
    ));
    assert!(!destination.join("wait.bin").exists());

    let _ = request;
    fs::remove_dir_all(source).ok();
    fs::remove_dir_all(destination).ok();
}
