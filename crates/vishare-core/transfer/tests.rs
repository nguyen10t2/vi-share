//! Test transfer engine (`docs/todos/phase-3-transfer.md` §2–4).

use std::fs::{self, File};
use std::net::UdpSocket;
#[cfg(unix)]
use std::os::fd::{IntoRawFd, OwnedFd};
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
    let client = Control::spawn(send, recv, pair.client.clone());
    let server = Control::spawn(server_send, server_recv, pair.server.clone());
    (pair, client, server)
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

#[tokio::test(start_paused = true)]
async fn queued_decision_stays_alive_and_accepts_after_original_deadline() {
    let (tx, mut rx) = mpsc::channel(8);
    let waiting = tokio::spawn(async move { wait_for_decision(&mut rx).await });
    for _ in 0..3 {
        tokio::time::advance(RESPONSE_TIMEOUT - Duration::from_secs(1)).await;
        tx.send(Msg::TransferQueued { file_id: 1 }).await.unwrap();
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());
    }
    tx.send(Msg::TransferAccept { file_id: 1 }).await.unwrap();
    assert!(waiting.await.unwrap().is_ok());
}

#[tokio::test(start_paused = true)]
async fn queued_decision_has_a_total_deadline_despite_heartbeats() {
    let (tx, mut rx) = mpsc::channel(8);
    let waiting = tokio::spawn(async move { wait_for_decision(&mut rx).await });
    tokio::task::yield_now().await;
    for _ in 0..4 {
        tokio::time::advance(RESPONSE_TIMEOUT - Duration::from_secs(1)).await;
        tx.send(Msg::TransferQueued { file_id: 1 }).await.unwrap();
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());
    }
    tokio::time::advance(Duration::from_secs(4)).await;
    assert!(matches!(
        waiting.await.unwrap(),
        Err(TransferError::Timeout(QUEUED_DECISION_TIMEOUT))
    ));
}

#[tokio::test(start_paused = true)]
async fn queued_decision_times_out_without_heartbeat_and_handles_cancel() {
    let (tx, mut rx) = mpsc::channel(8);
    let waiting = tokio::spawn(async move { wait_for_decision(&mut rx).await });
    tx.send(Msg::TransferQueued { file_id: 1 }).await.unwrap();
    tokio::task::yield_now().await;
    tokio::time::advance(RESPONSE_TIMEOUT).await;
    assert!(matches!(
        waiting.await.unwrap(),
        Err(TransferError::Timeout(_))
    ));

    let (tx, mut rx) = mpsc::channel(8);
    tx.send(Msg::TransferQueued { file_id: 2 }).await.unwrap();
    tx.send(Msg::TransferCancel { file_id: 2 }).await.unwrap();
    assert!(matches!(
        wait_for_decision(&mut rx).await,
        Err(TransferError::Cancelled)
    ));
}

#[tokio::test]
async fn queued_decision_handles_rejection_closed_and_unexpected_message() {
    let (tx, mut rx) = mpsc::channel(8);
    tx.send(Msg::TransferQueued { file_id: 1 }).await.unwrap();
    tx.send(Msg::TransferReject {
        file_id: 1,
        reason: RejectReason::Busy,
    })
    .await
    .unwrap();
    assert!(matches!(
        wait_for_decision(&mut rx).await,
        Err(TransferError::Rejected(RejectReason::Busy))
    ));

    let (tx, mut rx) = mpsc::channel(1);
    drop(tx);
    assert!(matches!(
        wait_for_decision(&mut rx).await,
        Err(TransferError::Closed)
    ));

    let (tx, mut rx) = mpsc::channel(1);
    tx.send(Msg::TransferDone { file_id: 1 }).await.unwrap();
    assert!(matches!(
        wait_for_decision(&mut rx).await,
        Err(TransferError::UnexpectedMessage(_))
    ));
}

#[tokio::test]
async fn chat_is_bidirectional_and_does_not_block_transfer_control() {
    let source = temp_dir();
    let path = write_file(&source, "chat-transfer.txt", b"data");
    let (pair, client, server) = control_pair().await;
    let sender = Sender::new(pair.client.clone(), Arc::clone(&client));
    let receiver = Receiver::start(pair.server.clone(), Arc::clone(&server), |_| Decision::Ask);
    let sending = tokio::spawn(async move { sender.send_file(1, path).await });
    assert_eq!(
        receiver
            .next_request(Duration::from_secs(5))
            .await
            .unwrap()
            .file_id,
        1
    );
    client.send_chat("Xin chào").await.unwrap();
    server.send_chat("Hello").await.unwrap();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), server.next_chat())
            .await
            .unwrap(),
        Some("Xin chào".into())
    );
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), client.next_chat())
            .await
            .unwrap(),
        Some("Hello".into())
    );
    assert!(matches!(
        client.send_chat("  ").await,
        Err(TransferError::InvalidChat)
    ));
    assert!(matches!(
        client.send_chat(&"x".repeat(MAX_CHAT_BYTES + 1)).await,
        Err(TransferError::InvalidChat)
    ));
    receiver.reject(1, RejectReason::Declined).unwrap();
    assert!(matches!(
        sending.await.unwrap(),
        Err(TransferError::Rejected(_))
    ));
    fs::remove_dir_all(source).ok();
}

#[tokio::test]
async fn drain_chat_collects_buffered_messages_in_order() {
    let (_pair, client, server) = control_pair().await;
    client.send_chat("first").await.unwrap();
    client.send_chat("second").await.unwrap();

    let messages = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let messages = server.drain_chat().await;
            if messages.len() == 2 {
                return messages;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(messages, ["first", "second"]);
}

#[tokio::test]
async fn oversized_incoming_chat_closes_connection() {
    let (pair, client, _server) = control_pair().await;
    client
        .send(&Msg::ChatMessage {
            text: "x".repeat(MAX_CHAT_BYTES + 1),
        })
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), pair.client.closed())
        .await
        .unwrap();
}

#[tokio::test]
async fn overflowing_chat_queue_does_not_close_connection() {
    let (pair, client, server) = control_pair().await;
    for _ in 0..33 {
        client.send_chat("message").await.unwrap();
    }
    assert!(
        tokio::time::timeout(Duration::from_secs(5), server.next_chat())
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(100), pair.client.closed())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn pending_user_decision_notifies_sender_before_rejection() {
    let (pair, client_control, server_control) = control_pair().await;
    let receiver = Receiver::start(pair.server.clone(), server_control, |_| Decision::Ask);
    let mut responses = client_control.register(91);
    client_control
        .send(&Msg::TransferRequest {
            file_id: 91,
            filename: "pending.txt".into(),
            size: 0,
        })
        .await
        .unwrap();
    assert_eq!(
        receiver
            .next_request(Duration::from_secs(5))
            .await
            .unwrap()
            .file_id,
        91
    );
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), responses.recv())
            .await
            .unwrap(),
        Some(Msg::TransferQueued { file_id: 91 })
    );
    receiver.reject(91, RejectReason::Declined).unwrap();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), responses.recv())
            .await
            .unwrap(),
        Some(Msg::TransferReject {
            file_id: 91,
            reason: RejectReason::Declined,
        })
    );
}

#[tokio::test]
async fn cancellation_removes_pending_user_request() {
    let source = temp_dir();
    let path = write_file(&source, "cancel-pending.txt", b"data");
    let (pair, client_control, server_control) = control_pair().await;
    let sender = Sender::new(pair.client.clone(), client_control);
    let receiver = Receiver::start(pair.server.clone(), server_control, |_| Decision::Ask);
    let task_sender = sender.clone();
    let task = tokio::spawn(async move { task_sender.send_file(91, path).await });
    assert_eq!(
        receiver
            .next_request(Duration::from_secs(5))
            .await
            .unwrap()
            .file_id,
        91
    );
    sender.cancel(91).await.unwrap();
    assert!(matches!(task.await.unwrap(), Err(TransferError::Cancelled)));
    let (id, result) = receiver.next_with_id(Duration::from_secs(5)).await.unwrap();
    assert_eq!(id, 91);
    assert!(matches!(result, Err(TransferError::Cancelled)));
    assert!(matches!(
        receiver.reject(91, RejectReason::Declined),
        Err(TransferError::Closed)
    ));
    fs::remove_dir_all(source).ok();
}

#[tokio::test]
async fn cancellation_after_accept_stops_before_file_data() {
    let destination = temp_dir();
    let target = destination.join("cancel-after-accept.txt");
    let (pair, client_control, server_control) = control_pair().await;
    let receiver = Receiver::start(pair.server.clone(), server_control, |_| Decision::Ask);
    let mut responses = client_control.register(91);
    client_control
        .send(&Msg::TransferRequest {
            file_id: 91,
            filename: "cancel-after-accept.txt".into(),
            size: 4,
        })
        .await
        .unwrap();
    receiver.next_request(Duration::from_secs(5)).await.unwrap();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), responses.recv())
            .await
            .unwrap(),
        Some(Msg::TransferQueued { file_id: 91 })
    );
    receiver.accept(91, Target::Path(target.clone())).unwrap();
    client_control
        .send(&Msg::TransferCancel { file_id: 91 })
        .await
        .unwrap();
    let (id, result) = receiver.next_with_id(Duration::from_secs(5)).await.unwrap();
    assert_eq!(id, 91);
    assert!(matches!(result, Err(TransferError::Cancelled)));
    assert!(!target.exists());
    fs::remove_dir_all(destination).ok();
}

#[tokio::test]
async fn pending_receive_requests_are_bounded_and_cancel_frees_space() {
    let (pair, client_control, server_control) = control_pair().await;
    let receiver = Receiver::start(pair.server.clone(), server_control, |_| Decision::Ask);

    for file_id in 0..=TRANSFER_LIMIT as u64 {
        let mut responses = client_control.register(file_id);
        client_control
            .send(&Msg::TransferRequest {
                file_id,
                filename: format!("{file_id}.txt"),
                size: 0,
            })
            .await
            .unwrap();
        let response = tokio::time::timeout(Duration::from_secs(5), responses.recv())
            .await
            .unwrap();
        if file_id < TRANSFER_LIMIT as u64 {
            assert_eq!(response, Some(Msg::TransferQueued { file_id }));
        } else {
            assert_eq!(
                response,
                Some(Msg::TransferReject {
                    file_id,
                    reason: RejectReason::Busy,
                })
            );
        }
    }

    client_control
        .send(&Msg::TransferCancel { file_id: 0 })
        .await
        .unwrap();
    let (id, result) = receiver.next_with_id(Duration::from_secs(5)).await.unwrap();
    assert_eq!(id, 0);
    assert!(matches!(result, Err(TransferError::Cancelled)));

    let mut responses = client_control.register(100);
    client_control
        .send(&Msg::TransferRequest {
            file_id: 100,
            filename: "new.txt".into(),
            size: 0,
        })
        .await
        .unwrap();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), responses.recv())
            .await
            .unwrap(),
        Some(Msg::TransferQueued { file_id: 100 })
    );
}

#[tokio::test]
async fn receive_limit_queues_five_and_rejects_overflow() {
    let destination = temp_dir();
    let (pair, client_control, server_control) = control_pair().await;
    let dest = destination.clone();
    let receiver = Receiver::start(pair.server.clone(), server_control, move |incoming| {
        Decision::Accept(Target::Path(dest.join(&incoming.filename)))
    });
    let mut responses = Vec::new();
    for id in 0..=(TRANSFER_LIMIT * 2) as u64 {
        let mut rx = client_control.register(id);
        client_control
            .send(&Msg::TransferRequest {
                file_id: id,
                filename: format!("{id}.txt"),
                size: 1,
            })
            .await
            .unwrap();
        if id < TRANSFER_LIMIT as u64 {
            assert_eq!(
                tokio::time::timeout(Duration::from_secs(5), rx.recv())
                    .await
                    .unwrap(),
                Some(Msg::TransferAccept { file_id: id })
            );
        } else if id == (TRANSFER_LIMIT * 2) as u64 {
            assert_eq!(
                tokio::time::timeout(Duration::from_secs(5), rx.recv())
                    .await
                    .unwrap(),
                Some(Msg::TransferReject {
                    file_id: id,
                    reason: RejectReason::Busy,
                })
            );
        }
        responses.push(rx);
    }
    for rx in &mut responses[TRANSFER_LIMIT..TRANSFER_LIMIT * 2] {
        assert!(rx.try_recv().is_err());
    }
    assert!(receiver.progress_for(0).unwrap().is_active());
    assert!(
        !receiver
            .progress_for(TRANSFER_LIMIT as u64)
            .unwrap()
            .is_active()
    );
    client_control
        .send(&Msg::TransferCancel {
            file_id: (TRANSFER_LIMIT + 1) as u64,
        })
        .await
        .unwrap();
    let (id, result) = receiver.next_with_id(Duration::from_secs(5)).await.unwrap();
    assert_eq!(id, (TRANSFER_LIMIT + 1) as u64);
    assert!(matches!(result, Err(TransferError::Cancelled)));

    client_control
        .send(&Msg::TransferCancel { file_id: 0 })
        .await
        .unwrap();
    let (id, result) = receiver.next_with_id(Duration::from_secs(5)).await.unwrap();
    assert_eq!(id, 0);
    assert!(matches!(result, Err(TransferError::Cancelled)));
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), responses[TRANSFER_LIMIT].recv())
            .await
            .unwrap(),
        Some(Msg::TransferAccept {
            file_id: TRANSFER_LIMIT as u64,
        })
    );
    assert!(
        receiver
            .progress_for(TRANSFER_LIMIT as u64)
            .unwrap()
            .is_active()
    );
    drop(receiver);
    fs::remove_dir_all(destination).ok();
}

#[tokio::test]
async fn concurrent_receive_progress_and_failures_are_independent() {
    let destination = temp_dir();
    let (pair, client_control, server_control) = control_pair().await;
    let dest = destination.clone();
    let receiver = Receiver::start(pair.server.clone(), server_control, move |incoming| {
        Decision::Accept(Target::Path(dest.join(&incoming.filename)))
    });
    for (id, size) in [(0, 6), (1, 5)] {
        let mut responses = client_control.register(id);
        client_control
            .send(&Msg::TransferRequest {
                file_id: id,
                filename: format!("{id}.txt"),
                size,
            })
            .await
            .unwrap();
        assert_eq!(
            responses.recv().await,
            Some(Msg::TransferAccept { file_id: id })
        );
        client_control
            .send(&Msg::FileMetadata {
                file_id: id,
                filename: format!("{id}.txt"),
                size,
            })
            .await
            .unwrap();
    }
    let mut first = pair.client.open_uni().await.unwrap();
    first.write_all(&0u64.to_le_bytes()).await.unwrap();
    first.write_all(b"abc").await.unwrap();
    let mut second = pair.client.open_uni().await.unwrap();
    second.write_all(&1u64.to_le_bytes()).await.unwrap();
    second.write_all(b"hello").await.unwrap();
    let p0 = receiver.progress_for(0).unwrap();
    let p1 = receiver.progress_for(1).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if p0.snapshot().1 == 3 && p1.snapshot().1 == 5 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(p0.snapshot(), ("0.txt".into(), 3, 6));
    assert_eq!(p1.snapshot(), ("1.txt".into(), 5, 5));

    client_control
        .send(&Msg::TransferCancel { file_id: 0 })
        .await
        .unwrap();
    let (id, result) = receiver.next_with_id(Duration::from_secs(5)).await.unwrap();
    assert_eq!(id, 0);
    assert!(matches!(result, Err(TransferError::Cancelled)));
    drop(first);
    assert!(receiver.progress_for(0).is_none());
    assert!(receiver.progress_for(1).is_some());
    second.finish().unwrap();
    client_control
        .send(&Msg::FileComplete {
            file_id: 1,
            blake3: *blake3::hash(b"hello").as_bytes(),
        })
        .await
        .unwrap();
    let (id, result) = receiver.next_with_id(Duration::from_secs(5)).await.unwrap();
    assert_eq!(id, 1);
    assert!(result.is_ok());
    assert_eq!(fs::read(destination.join("1.txt")).unwrap(), b"hello");
    fs::remove_dir_all(destination).ok();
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
        assert_eq!(sent.file_id, received.file_id);
        assert_eq!(sent.filename, received.filename);
        assert_eq!(sent.size, received.size);
        assert_eq!(sent.blake3, received.blake3);
        assert_eq!(received.size, bytes.len() as u64);
        assert_eq!(fs::read(destination.join(name)).unwrap(), *bytes);
    }

    fs::remove_dir_all(source).ok();
    fs::remove_dir_all(destination).ok();
}

#[tokio::test]
async fn second_send_is_rejected_until_first_finishes() {
    let source = temp_dir();
    let (pair, client_control, server_control) = control_pair().await;
    let sender = Sender::new(pair.client.clone(), Arc::clone(&client_control));
    let other_sender = Sender::new(pair.client.clone(), client_control);
    let receiver = Receiver::start(pair.server.clone(), server_control, |_| Decision::Ask);
    let path = write_file(&source, "file.bin", b"data");
    let first = {
        let sender = sender.clone();
        let path = path.clone();
        tokio::spawn(async move { sender.send_file(1, path).await })
    };
    assert_eq!(
        receiver
            .next_request(Duration::from_secs(5))
            .await
            .unwrap()
            .file_id,
        1
    );
    assert!(matches!(
        other_sender.send_file(2, &path).await,
        Err(TransferError::Busy)
    ));
    receiver.reject(1, RejectReason::Declined).unwrap();
    assert!(matches!(
        first.await.unwrap(),
        Err(TransferError::Rejected(_))
    ));
    let retry = {
        let path = path.clone();
        tokio::spawn(async move { other_sender.send_file(2, path).await })
    };
    assert_eq!(
        receiver
            .next_request(Duration::from_secs(5))
            .await
            .unwrap()
            .file_id,
        2
    );
    receiver.reject(2, RejectReason::Declined).unwrap();
    assert!(matches!(
        retry.await.unwrap(),
        Err(TransferError::Rejected(_))
    ));
    fs::remove_dir_all(source).ok();
}

#[tokio::test]
async fn dropping_send_future_closes_session_and_releases_slot() {
    let source = temp_dir();
    let path = write_file(&source, "interrupted.bin", b"data");
    let (pair, client_control, server_control) = control_pair().await;
    let sender = Sender::new(pair.client.clone(), Arc::clone(&client_control));
    let receiver = Receiver::start(pair.server.clone(), server_control, |_| Decision::Ask);
    let task = tokio::spawn(async move { sender.send_file(7, path).await });
    assert_eq!(
        receiver
            .next_request(Duration::from_secs(5))
            .await
            .unwrap()
            .file_id,
        7
    );
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    tokio::time::timeout(Duration::from_secs(5), pair.server.closed())
        .await
        .unwrap();
    assert!(!client_control.sending.load(Ordering::Relaxed));
    assert!(!client_control.cancels.lock().unwrap().contains_key(&7));
    fs::remove_dir_all(source).ok();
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
async fn duplicate_transfer_id_does_not_replace_cancellation_flag() {
    let (_pair, client, _) = control_pair().await;
    let flag = client.try_register_cancel(77).unwrap();
    assert!(client.try_register_cancel(77).is_none());
    assert!(!flag.load(Ordering::Relaxed));
    client.unregister(77);
    assert!(client.try_register_cancel(77).is_some());
    client.unregister(77);
}

#[tokio::test]
async fn send_rejects_id_already_used_by_incoming_request() {
    let source = temp_dir();
    let path = write_file(&source, "id.bin", b"data");
    let (pair, client_control, server_control) = control_pair().await;
    let receiver = Receiver::start(pair.client.clone(), Arc::clone(&client_control), |_| {
        Decision::Ask
    });
    server_control
        .send(&Msg::TransferRequest {
            file_id: 77,
            filename: "incoming".into(),
            size: 1,
        })
        .await
        .unwrap();
    assert_eq!(
        receiver
            .next_request(Duration::from_secs(5))
            .await
            .unwrap()
            .file_id,
        77
    );
    let sender = Sender::new(pair.client.clone(), Arc::clone(&client_control));
    assert!(matches!(
        sender.send_file(77, path).await,
        Err(TransferError::Duplicate)
    ));
    assert!(!client_control.sending.load(Ordering::Relaxed));
    receiver.reject(77, RejectReason::Declined).unwrap();
    fs::remove_dir_all(source).ok();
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
        })
        .await
        .unwrap();
    loop {
        match responses.recv().await {
            Some(Msg::TransferQueued { .. }) => continue,
            Some(Msg::TransferAccept { .. }) => break,
            other => panic!("unexpected response: {other:?}"),
        }
    }

    client_control
        .send(&Msg::FileMetadata {
            file_id,
            filename: "bad.bin".into(),
            size: 3,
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

#[cfg(unix)]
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
    let dest_fd: OwnedFd = File::create(&dest_path).unwrap().into();

    let receiver = Receiver::start(pair.server.clone(), server_control, move |_| {
        Decision::Accept(Target::Fd(dest_fd.try_clone().unwrap()))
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
async fn rejected_request_is_identified_while_another_receive_completes() {
    let destination = temp_dir();
    let (pair, client_control, server_control) = control_pair().await;
    let receiver = Receiver::start(pair.server.clone(), server_control, |_| Decision::Ask);
    let mut responses = client_control.register(1);
    for file_id in [1, 2] {
        client_control
            .send(&Msg::TransferRequest {
                file_id,
                filename: format!("{file_id}.bin"),
                size: 3,
            })
            .await
            .unwrap();
    }
    let first = receiver.next_request(Duration::from_secs(5)).await.unwrap();
    let second = receiver.next_request(Duration::from_secs(5)).await.unwrap();
    assert_eq!((first.file_id, second.file_id), (1, 2));
    receiver
        .accept(1, Target::Path(destination.join("1.bin")))
        .unwrap();
    loop {
        match responses.recv().await {
            Some(Msg::TransferQueued { .. }) => continue,
            Some(Msg::TransferAccept { .. }) => break,
            other => panic!("unexpected response: {other:?}"),
        }
    }
    receiver.reject(2, RejectReason::Declined).unwrap();
    let (id, result) = receiver.next_with_id(Duration::from_secs(5)).await.unwrap();
    assert_eq!(id, 2);
    assert!(matches!(
        result,
        Err(TransferError::Rejected(RejectReason::Declined))
    ));
    client_control
        .send(&Msg::FileMetadata {
            file_id: 1,
            filename: "1.bin".into(),
            size: 3,
        })
        .await
        .unwrap();
    let mut stream = pair.client.open_uni().await.unwrap();
    stream.write_all(&1u64.to_le_bytes()).await.unwrap();
    stream.write_all(b"abc").await.unwrap();
    stream.finish().unwrap();
    client_control
        .send(&Msg::FileComplete {
            file_id: 1,
            blake3: *blake3::hash(b"abc").as_bytes(),
        })
        .await
        .unwrap();
    let (id, result) = receiver.next_with_id(Duration::from_secs(5)).await.unwrap();
    assert_eq!(id, 1);
    assert_eq!(result.unwrap().file_id, 1);
    assert_eq!(fs::read(destination.join("1.bin")).unwrap(), b"abc");
    fs::remove_dir_all(destination).ok();
}

#[tokio::test]
async fn expired_request_is_not_delivered_and_result_identifies_it() {
    let (pair, client_control, server_control) = control_pair().await;
    let receiver = Receiver::start(pair.server.clone(), server_control, |_| Decision::Ask);
    client_control
        .send(&Msg::TransferRequest {
            file_id: 42,
            filename: "expired.bin".into(),
            size: 0,
        })
        .await
        .unwrap();
    // Ensure the request has reached the receiver before advancing its answer deadline.
    tokio::time::sleep(Duration::from_millis(50)).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(121)).await;
    let (id, result) = receiver.next_with_id(Duration::from_secs(1)).await.unwrap();
    assert_eq!(id, 42);
    assert!(matches!(result, Err(TransferError::Timeout(_))));
    assert!(receiver.try_next_request().is_none());
    assert!(
        receiver
            .next_request(Duration::from_millis(1))
            .await
            .is_none()
    );
    assert!(matches!(
        receiver.reject(42, RejectReason::Declined),
        Err(TransferError::Closed)
    ));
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn finalization_precedes_ack_and_failure_cancels_only_that_transfer() {
    let source = temp_dir();
    let destination = temp_dir();
    let (pair, client_control, server_control) = control_pair().await;
    let sender = Sender::new(pair.client.clone(), client_control);
    let receiver = Receiver::start(pair.server.clone(), server_control, |_| Decision::Ask);
    let path = write_file(&source, "file.bin", b"verified");
    let send = {
        let sender = sender.clone();
        let path = path.clone();
        tokio::spawn(async move { sender.send_file(1, path).await })
    };
    let request = receiver.next_request(Duration::from_secs(5)).await.unwrap();
    let file = File::create(destination.join("first.part")).unwrap();
    let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    receiver
        .accept(
            request.file_id,
            Target::Finalize(
                file.into(),
                Box::new(move || {
                    let _ = entered_tx.send(());
                    release_rx.recv().unwrap();
                    Err(std::io::Error::other("finalization failed"))
                }),
            ),
        )
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), entered_rx)
        .await
        .unwrap()
        .unwrap();
    assert!(!send.is_finished());
    release_tx.send(()).unwrap();
    assert!(
        receiver
            .next(Duration::from_secs(5))
            .await
            .unwrap()
            .is_err()
    );
    assert!(
        tokio::time::timeout(Duration::from_secs(5), send)
            .await
            .unwrap()
            .unwrap()
            .is_err()
    );
    assert_eq!(
        fs::read(destination.join("first.part")).unwrap(),
        b"verified"
    );

    let send = tokio::spawn(async move { sender.send_file(2, path).await });
    let request = receiver.next_request(Duration::from_secs(5)).await.unwrap();
    receiver
        .accept(
            request.file_id,
            Target::Path(destination.join("second.bin")),
        )
        .unwrap();
    assert!(receiver.next(Duration::from_secs(5)).await.unwrap().is_ok());
    assert!(send.await.unwrap().is_ok());
    fs::remove_dir_all(source).ok();
    fs::remove_dir_all(destination).ok();
}

#[tokio::test]
async fn duplicate_cancels_do_not_block_other_control_messages() {
    let (_pair, client, server) = control_pair().await;
    let _unread = server.register(12);
    let flag = server.register_cancel(12);
    for _ in 0..100 {
        client
            .send(&Msg::TransferCancel { file_id: 12 })
            .await
            .unwrap();
    }
    client
        .send(&Msg::TransferRequest {
            file_id: 14,
            filename: "ok".into(),
            size: 0,
        })
        .await
        .unwrap();
    let request = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(Msg::TransferRequest { file_id, .. }) = server.next_incoming().await {
                break file_id;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(request, 14);
    assert!(flag.load(Ordering::Relaxed));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancel_during_cancellable_finalization_prevents_publication() {
    let source = temp_dir();
    let destination = temp_dir();
    let (pair, client_control, server_control) = control_pair().await;
    let sender = Sender::new(pair.client.clone(), client_control);
    let receiver = Receiver::start(pair.server.clone(), Arc::clone(&server_control), |_| {
        Decision::Ask
    });
    let path = write_file(&source, "file.bin", b"verified");
    let task = {
        let sender = sender.clone();
        tokio::spawn(async move { sender.send_file(5, path).await })
    };
    let request = receiver.next_request(Duration::from_secs(5)).await.unwrap();
    let file = File::create(destination.join("partial")).unwrap();
    let final_path = destination.join("final");
    let published = final_path.clone();
    let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    receiver
        .accept(
            request.file_id,
            Target::FinalizeCancellable(
                file.into(),
                Box::new(move |cancel| {
                    let _ = entered_tx.send(());
                    release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                    if cancel.load(Ordering::Relaxed) {
                        return Err(std::io::Error::other("cancelled"));
                    }
                    fs::write(published, b"published")
                }),
            ),
        )
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), entered_rx)
        .await
        .unwrap()
        .unwrap();
    sender.cancel(5).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let cancelled = server_control
                .cancels
                .lock()
                .unwrap()
                .get(&5)
                .is_some_and(|flag| flag.load(Ordering::Relaxed));
            if cancelled {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap(),
        Err(TransferError::Cancelled)
    ));
    release_tx.send(()).unwrap();
    assert!(
        receiver
            .next(Duration::from_secs(5))
            .await
            .unwrap()
            .is_err()
    );
    assert!(!final_path.exists());
    assert_eq!(fs::read(destination.join("partial")).unwrap(), b"verified");
    fs::remove_dir_all(source).ok();
    fs::remove_dir_all(destination).ok();
}

#[tokio::test]
async fn interrupted_cancel_write_closes_shared_connection() {
    let (pair, client, _server) = control_pair().await;
    let sender = Sender::new(pair.client.clone(), Arc::clone(&client));
    let _guard = client.send.lock().await;
    sender
        .cancel_with_deadline(17, Duration::from_millis(20))
        .await;
    tokio::time::timeout(Duration::from_secs(2), pair.client.closed())
        .await
        .unwrap();
}
