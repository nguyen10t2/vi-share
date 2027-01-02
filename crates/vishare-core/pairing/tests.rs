//! Test P3 — parity SAS (desktop): loopback parity, golden value, format, MITM 2 session.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::Duration;

use quinn::{Endpoint, EndpointConfig, TokioRuntime};

use super::sas::{self, SAS_OUTPUT_LEN};
use super::{ClientSession, HostSession, Invitation, LinkBand, QrError};
use crate::transfer::{Decision, Receiver, Sender, Target};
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
        client_endpoint
            .connect(server_addr, config::SERVER_NAME)
            .unwrap(),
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

// --- QR invitation ---

#[test]
fn qr_roundtrip_with_optional_group_credentials() {
    let invitation = sample_invitation().with_group_credentials(
        "DIRECT-ab-vivo Y02",
        "p@ss word&+",
        Some(LinkBand::FiveGhz),
    );
    let encoded = invitation.encode();
    assert!(encoded.contains("&ssid=") && encoded.contains("&pass="));
    assert!(encoded.ends_with("&band=5"));
    let decoded = Invitation::decode(&encoded, 0).unwrap();
    assert_eq!(decoded.ssid.as_deref(), Some("DIRECT-ab-vivo Y02"));
    assert_eq!(decoded.passphrase.as_deref(), Some("p@ss word&+"));
    assert_eq!(decoded.band, Some(LinkBand::FiveGhz));
    assert_eq!(decoded.addr, invitation.addr);
    assert_eq!(decoded.fingerprint, invitation.fingerprint);
}

#[test]
fn qr_without_credentials_stays_compatible() {
    let encoded = sample_invitation().encode();
    assert!(!encoded.contains("ssid="));
    assert!(!encoded.contains("band="));
    assert_eq!(Invitation::decode(&encoded, 0).unwrap().ssid, None);
}

#[test]
fn link_band_maps_from_group_frequency() {
    assert_eq!(LinkBand::from_frequency_mhz(2412), Some(LinkBand::TwoGhz));
    assert_eq!(LinkBand::from_frequency_mhz(5180), Some(LinkBand::FiveGhz));
    assert_eq!(LinkBand::from_frequency_mhz(5955), Some(LinkBand::SixGhz));
    assert_eq!(LinkBand::from_frequency_mhz(0), None);
    assert_eq!(LinkBand::from_code(5), Some(LinkBand::FiveGhz));
    assert_eq!(LinkBand::from_code(7), None);
}

#[test]
fn qr_rejects_unknown_band() {
    let mut payload = sample_invitation().encode();
    payload.push_str("&band=9");
    assert_eq!(Invitation::decode(&payload, 0), Err(QrError::Malformed));
}

fn sample_invitation() -> Invitation {
    Invitation {
        sid: [1u8; 16],
        nonce: [2u8; 16],
        addr: SocketAddr::from(([192, 168, 49, 1], 45678)),
        fingerprint: [3u8; 32],
        expires_at: 2_000_000_000,
        ssid: None,
        passphrase: None,
        band: None,
    }
}

#[test]
fn qr_roundtrip() {
    let invitation = sample_invitation();
    let payload = invitation.encode();
    assert!(payload.starts_with("vishare-pair.v1?"));
    let decoded = Invitation::decode(&payload, 1_900_000_000).unwrap();
    assert_eq!(decoded, invitation);
}

#[test]
fn qr_rejects_expired_wrong_version_and_missing_fields() {
    let invitation = sample_invitation();
    let payload = invitation.encode();
    assert_eq!(
        Invitation::decode(&payload, invitation.expires_at),
        Err(QrError::Expired)
    );
    assert!(matches!(
        Invitation::decode("vishare-pair.v2?sid=x", 0),
        Err(QrError::WrongVersion(_))
    ));
    let missing = payload.replace("&nonce=AgICAgICAgICAgICAgICAg", "");
    assert!(Invitation::decode(&missing, 0).is_err());
}

#[test]
fn base64url_vectors() {
    for (plain, encoded) in [
        ("", ""),
        ("f", "Zg"),
        ("fo", "Zm8"),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg"),
        ("fooba", "Zm9vYmE"),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(super::qr::b64url_encode(plain.as_bytes()), encoded);
        assert_eq!(super::qr::b64url_decode(encoded).unwrap(), plain.as_bytes());
    }
    assert!(super::qr::b64url_decode("!!!!").is_err());
}

// --- Pairing session A/B ---

async fn host() -> HostSession {
    HostSession::create(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)), "A").unwrap()
}

#[tokio::test]
async fn happy_path_sas_matches_and_pair_confirms() {
    let mut host = host().await;
    let invitation = host.invitation().clone();

    let (accepted, client) = tokio::join!(
        host.accept(Duration::from_secs(5)),
        ClientSession::connect(invitation, "B", Duration::from_secs(5)),
    );
    accepted.unwrap();
    let mut client = client.unwrap();

    let sas = host.sas().unwrap().to_owned();
    assert_eq!(sas, client.sas().unwrap());
    assert_eq!(sas.len(), 9);
    assert_eq!(host.state(), super::PairingState::SasPending);

    let (host_confirmed, client_confirmed) = tokio::join!(
        host.confirm(Duration::from_secs(5)),
        client.confirm(Duration::from_secs(5)),
    );
    host_confirmed.unwrap();
    client_confirmed.unwrap();
    assert_eq!(host.state(), super::PairingState::Paired);
    assert_eq!(client.state(), super::PairingState::Paired);
}

#[tokio::test]
async fn wrong_fingerprint_fails_handshake() {
    let mut host = host().await;
    let mut invitation = host.invitation().clone();
    invitation.fingerprint[0] ^= 0xff;

    let (accepted, client) = tokio::join!(
        host.accept(Duration::from_secs(5)),
        ClientSession::connect(invitation, "B", Duration::from_secs(5)),
    );
    assert!(client.is_err());
    assert!(accepted.is_err());
}

#[tokio::test]
async fn wrong_sid_closes_connection_but_keeps_session() {
    let mut host = host().await;
    let good = host.invitation().clone();
    let mut bad = good.clone();
    bad.sid[0] ^= 0xff;

    let (accepted, client) = tokio::join!(
        host.accept(Duration::from_secs(5)),
        ClientSession::connect(bad, "B", Duration::from_secs(5)),
    );
    assert!(accepted.is_err());
    assert!(client.is_err());
    assert_eq!(host.state(), super::PairingState::InvitationReady);

    let (accepted, client) = tokio::join!(
        host.accept(Duration::from_secs(5)),
        ClientSession::connect(good, "B", Duration::from_secs(5)),
    );
    accepted.unwrap();
    client.unwrap();
}

#[tokio::test]
async fn sas_confirmation_times_out() {
    let mut host = host().await;
    let invitation = host.invitation().clone();
    let (accepted, _client) = tokio::join!(
        host.accept(Duration::from_secs(5)),
        ClientSession::connect(invitation, "B", Duration::from_secs(5)),
    );
    accepted.unwrap();

    let error = host.confirm(Duration::from_millis(10)).await.unwrap_err();
    assert!(matches!(error, super::SessionError::Timeout(_)));
}

#[tokio::test]
async fn reject_drops_sas_and_cancels() {
    let mut host = host().await;
    let invitation = host.invitation().clone();
    let (accepted, _client) = tokio::join!(
        host.accept(Duration::from_secs(5)),
        ClientSession::connect(invitation, "B", Duration::from_secs(5)),
    );
    accepted.unwrap();
    host.reject();
    assert_eq!(host.state(), super::PairingState::Cancelled);
    assert!(host.sas().is_none());
}

/// Ghép nối xong → transfer 1 file qua control stream, đúng đường Android sẽ đi.
#[tokio::test]
async fn paired_sessions_transfer_files() {
    use crate::transfer::Control;
    use std::fs;

    let mut host = host().await;
    let payload = host.invitation_payload();

    let dir = std::env::temp_dir().join(format!("vishare-pairing-{}", std::process::id()));
    let source = dir.join("source");
    let destination = dir.join("destination");
    fs::create_dir_all(&source).unwrap();
    fs::create_dir_all(&destination).unwrap();

    let bytes: Vec<u8> = (0..300_000).map(|i| (i % 253) as u8).collect();
    let file_path = source.join("paired.bin");
    fs::write(&file_path, &bytes).unwrap();
    let dest = destination.clone();
    let send_dir = source.clone();

    let (accepted, client) = tokio::join!(
        host.accept(Duration::from_secs(5)),
        ClientSession::connect_payload(&payload, "B", Duration::from_secs(5)),
    );
    accepted.unwrap();
    let mut client = client.unwrap();
    assert_eq!(host.sas().unwrap(), client.sas().unwrap());

    tokio::join!(
        host.confirm(Duration::from_secs(5)),
        client.confirm(Duration::from_secs(5)),
    )
    .0
    .unwrap();

    let (_ep, host_conn, hsend, hrecv) = host.into_transfer().unwrap();
    let (_ep, client_conn, csend, crecv) = client.into_transfer().unwrap();

    let host_control = Control::spawn(hsend, hrecv, host_conn.clone());
    let client_control = Control::spawn(csend, crecv, client_conn.clone());

    let receiver = Receiver::start(host_conn, host_control, move |incoming| {
        Decision::Accept(Target::Path(dest.join(&incoming.filename)))
    });
    let sender = Sender::new(client_conn, client_control);

    let send_file_path = send_dir.join("paired.bin");
    let sent = sender.send_file(1, &send_file_path).await.unwrap();
    let received = receiver
        .next(Duration::from_secs(10))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sent.blake3, received.blake3);
    assert_eq!(received.filename, "paired.bin");
    assert_eq!(fs::read(destination.join("paired.bin")).unwrap(), bytes);

    fs::remove_dir_all(&dir).ok();
}
