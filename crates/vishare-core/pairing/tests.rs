//! Test P3 — parity SAS (desktop): loopback parity, golden value, format, MITM 2 session.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;

use quinn::{Endpoint, EndpointConfig, TokioRuntime};

use super::sas::{self, SAS_OUTPUT_LEN};
use crate::transport::config;

/// 1 cặp connection QUIC loopback với cert tự sinh (tái dùng config PoC P2).
struct Pair {
    _client_endpoint: Endpoint,
    _server_endpoint: Endpoint,
    client_conn: quinn::Connection,
    server_conn: quinn::Connection,
}

async fn connected_pair() -> Pair {
    let runtime = Arc::new(TokioRuntime);

    let server_socket = UdpSocket::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
    let server_addr = server_socket.local_addr().unwrap();
    let server_endpoint = Endpoint::new(
        EndpointConfig::default(),
        Some(config::server_config().unwrap()),
        server_socket,
        runtime.clone(),
    )
    .unwrap();

    let client_socket = UdpSocket::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
    let mut client_endpoint =
        Endpoint::new(EndpointConfig::default(), None, client_socket, runtime).unwrap();
    client_endpoint.set_default_client_config(config::client_config().unwrap());

    let (client_conn, server_conn) = tokio::join!(
        client_endpoint.connect(server_addr, config::SERVER_NAME).unwrap(),
        async {
            server_endpoint
                .accept()
                .await
                .expect("server nhận được kết nối")
                .await
                .expect("handshake server thành công")
        }
    );
    let client_conn = client_conn.expect("handshake client thành công");

    Pair {
        _client_endpoint: client_endpoint,
        _server_endpoint: server_endpoint,
        client_conn,
        server_conn,
    }
}

fn test_sid() -> Vec<u8> {
    (0u8..sas::SID_LEN as u8).collect()
}

fn test_nonce() -> Vec<u8> {
    (100u8..100u8 + sas::NONCE_LEN as u8).collect()
}

#[test]
fn golden_sas_matches_reference_value() {
    // 0x00BC614E = 12345678 → đúng ví dụ "1234 5678" trong pairing-protocol.md §5.1.
    let golden = [0x00, 0xBC, 0x61, 0x4E];
    assert_eq!(sas::derive_sas(golden), "1234 5678");
}

#[test]
fn sas_wraps_modulo_and_groups_digits() {
    // u32::MAX % 10^8 = 94967295.
    let max = [0xFF, 0xFF, 0xFF, 0xFF];
    assert_eq!(sas::derive_sas(max), "9496 7295");
    assert_eq!(sas::derive_sas([0u8; SAS_OUTPUT_LEN]), "0000 0000");
}

#[test]
fn sas_context_requires_fixed_lengths() {
    assert!(sas::sas_context(&[0u8; sas::SID_LEN], &[0u8; sas::NONCE_LEN]).is_ok());
    assert!(sas::sas_context(&[0u8; sas::SID_LEN - 1], &[0u8; sas::NONCE_LEN]).is_err());
    assert!(sas::sas_context(&[0u8; sas::SID_LEN], &[0u8; sas::NONCE_LEN + 1]).is_err());
}

#[tokio::test]
async fn loopback_exporter_parity_over_five_sessions() {
    for session in 0..5 {
        let pair = connected_pair().await;
        let (sid, nonce) = (test_sid(), test_nonce());
        let sas_client = super::export_sas(&pair.client_conn, &sid, &nonce).unwrap();
        let sas_server = super::export_sas(&pair.server_conn, &sid, &nonce).unwrap();
        assert_eq!(sas_client, sas_server, "SAS lệch ở session {session}");
    }
}

#[tokio::test]
async fn exporter_depends_on_pairing_context() {
    let pair = connected_pair().await;
    let other_nonce = vec![0u8; sas::NONCE_LEN];
    let sas_a = super::export_sas(&pair.client_conn, &test_sid(), &test_nonce()).unwrap();
    let sas_b = super::export_sas(&pair.client_conn, &test_sid(), &other_nonce).unwrap();
    assert_ne!(sas_a, sas_b, "context khác nhau phải cho SAS khác nhau");
}

#[tokio::test]
async fn mitm_two_sessions_yield_different_sas() {
    // MITM tạo 2 session TLS độc lập (B↔MITM, MITM↔A) → 2 mã phải khác nhau.
    let (session_1, session_2) = tokio::join!(connected_pair(), connected_pair());
    let (sid, nonce) = (test_sid(), test_nonce());
    let sas_1 = super::export_sas(&session_1.client_conn, &sid, &nonce).unwrap();
    let sas_2 = super::export_sas(&session_2.client_conn, &sid, &nonce).unwrap();
    assert_ne!(sas_1, sas_2, "2 session MITM phải cho SAS khác nhau");
}
