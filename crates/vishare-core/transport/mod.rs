//! Data-plane: dựng `quinn::Endpoint` từ UDP socket (hoặc FD bàn giao từ Kotlin),
//! chạy handshake client/server, và đóng endpoint đúng 1 lần.

pub mod config;
pub mod error;
pub mod insecure;
pub mod pinned;
pub mod state;

use std::net::{SocketAddr, UdpSocket};
#[cfg(unix)]
use std::os::fd::{FromRawFd, RawFd};
use std::sync::Arc;
use std::time::Duration;

use quinn::{Endpoint, EndpointConfig, TokioRuntime, VarInt};

use error::TransportError;
use state::EndpointState;

/// Bắt tay QUIC tối đa 30s (`docs/pairing-protocol.md`: handshake 30s).
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);

/// Chờ quinn driver đóng socket tối đa khi `stop_endpoint` (bounded, không treo FFI).
pub const STOP_DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

/// Mã đóng connection khi chủ động dừng (0 = graceful).
const CLOSE_ERROR_CODE: u32 = 0;
const CLOSE_REASON: &[u8] = b"vishare: stop_endpoint";

/// Dựng endpoint từ FD socket UDP do Kotlin bàn giao (Kotlin **không** được close sau đó).
///
/// `local_addr` là địa chỉ Kotlin đã bind — chỉ dùng để kiểm tra/ghi log.
#[cfg(unix)]
pub fn start_from_fd(
    fd: RawFd,
    local_addr: &str,
    server_mode: bool,
) -> Result<String, TransportError> {
    // SAFETY: Kotlin đã detach fd (quyền sở hữu chuyển sang Rust); socket bị drop = đóng fd đúng 1 lần.
    // Nhận quyền sở hữu TRƯỚC khi validate để mọi nhánh lỗi đều đóng fd, không leak.
    let socket = unsafe { UdpSocket::from_raw_fd(fd) };
    let requested: SocketAddr =
        local_addr
            .parse()
            .map_err(|source| TransportError::InvalidLocalAddr {
                addr: local_addr.to_owned(),
                source,
            })?;
    let bound = socket.local_addr()?;
    let summary = start_from_socket(socket, server_mode)?;
    Ok(format!(
        "fd={fd} requested={requested} bound={bound} {summary}"
    ))
}

/// Dựng endpoint từ socket UDP đã bind sẵn (desktop smoke test / test nội bộ).
pub fn start_from_socket(socket: UdpSocket, server_mode: bool) -> Result<String, TransportError> {
    let runtime = state::runtime()?;
    let server_config = if server_mode {
        Some(config::server_config()?)
    } else {
        None
    };

    let _enter = runtime.enter();
    let mut endpoint = Endpoint::new(
        EndpointConfig::default(),
        server_config,
        socket,
        Arc::new(TokioRuntime),
    )?;
    if !server_mode {
        endpoint.set_default_client_config(config::client_config()?);
    }
    let bound = endpoint.local_addr()?;

    state::with_state(|slot| {
        if slot.is_some() {
            return Err(TransportError::AlreadyStarted);
        }
        *slot = Some(EndpointState {
            endpoint,
            connection: None,
            server_mode,
        });
        Ok(())
    })?;

    let mode = if server_mode { "server" } else { "client" };
    Ok(format!("endpoint started mode={mode} bound={bound}"))
}

/// Client: kết nối tới `remote_addr` và chờ handshake xong.
pub fn connect_to(remote_addr: &str) -> Result<String, TransportError> {
    let remote: SocketAddr =
        remote_addr
            .parse()
            .map_err(|source| TransportError::InvalidRemoteAddr {
                addr: remote_addr.to_owned(),
                source,
            })?;
    let runtime = state::runtime()?;
    let endpoint = current_endpoint()?;

    let connection = runtime.block_on(async {
        let connecting = endpoint.connect(remote, config::SERVER_NAME)?;
        let connection = tokio::time::timeout(HANDSHAKE_TIMEOUT, connecting)
            .await
            .map_err(|_| TransportError::HandshakeTimeout(HANDSHAKE_TIMEOUT))??;
        Ok::<_, TransportError>(connection)
    })?;

    let established = connection.remote_address();
    state::with_state(|slot| {
        let state = slot.as_mut().ok_or(TransportError::NotStarted)?;
        state.connection = Some(connection);
        Ok(())
    })?;
    Ok(format!("handshake ok remote={established}"))
}

/// Server: chấp nhận 1 kết nối đến trong tối đa `timeout`.
pub fn accept_one(timeout: Duration) -> Result<String, TransportError> {
    let runtime = state::runtime()?;
    let endpoint = current_endpoint()?;

    let connection = runtime.block_on(async {
        let incoming = tokio::time::timeout(timeout, endpoint.accept())
            .await
            .map_err(|_| TransportError::AcceptTimeout(timeout))?
            .ok_or(TransportError::EndpointClosed)?;
        let connection = tokio::time::timeout(timeout, async move { incoming.await })
            .await
            .map_err(|_| TransportError::AcceptTimeout(timeout))??;
        Ok::<_, TransportError>(connection)
    })?;

    let peer = connection.remote_address();
    state::with_state(|slot| {
        let state = slot.as_mut().ok_or(TransportError::NotStarted)?;
        state.connection = Some(connection);
        Ok(())
    })?;
    Ok(format!("handshake ok peer={peer}"))
}

/// Đóng connection + endpoint; socket (fd) được đóng đúng 1 lần khi `Endpoint` bị drop.
pub fn stop_endpoint() -> Result<String, TransportError> {
    let stopped = state::with_state(|slot| Ok(slot.take()))?.ok_or(TransportError::NotStarted)?;
    let had_connection = stopped.connection.is_some();
    if let Some(connection) = &stopped.connection {
        connection.close(VarInt::from_u32(CLOSE_ERROR_CODE), CLOSE_REASON);
    }
    stopped
        .endpoint
        .close(VarInt::from_u32(CLOSE_ERROR_CODE), CLOSE_REASON);

    // Chờ quinn driver drain xong để socket/fd được thả thật sự trước khi trả về —
    // nếu không, bind lại ngay sẽ EADDRINUSE (socket đóng bất đồng bộ sau close).
    let runtime = state::runtime()?;
    let drained = runtime.block_on(async {
        tokio::time::timeout(STOP_DRAIN_TIMEOUT, stopped.endpoint.wait_idle())
            .await
            .is_ok()
    });
    drop(stopped);

    Ok(format!(
        "endpoint stopped connection_closed={had_connection} socket_fd=released drained={drained}"
    ))
}

fn current_endpoint() -> Result<Endpoint, TransportError> {
    state::with_state(|slot| {
        slot.as_ref()
            .map(|state| state.endpoint.clone())
            .ok_or(TransportError::NotStarted)
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::fd::IntoRawFd;

    #[test]
    fn endpoint_lifecycle_and_loopback_both_roles() {
        assert!(matches!(stop_endpoint(), Err(TransportError::NotStarted)));
        assert!(matches!(
            connect_to("invalid"),
            Err(TransportError::InvalidRemoteAddr { .. })
        ));
        assert!(matches!(
            state::with_connection::<_, TransportError>(|_| Ok(())),
            Err(TransportError::NotStarted)
        ));

        let invalid = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        assert!(matches!(
            start_from_fd(invalid.into_raw_fd(), "invalid", true),
            Err(TransportError::InvalidLocalAddr { .. })
        ));

        let socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let address = socket.local_addr().unwrap();
        let started = start_from_fd(socket.into_raw_fd(), &address.to_string(), true).unwrap();
        assert!(started.contains("mode=server"));
        assert!(matches!(
            state::with_connection::<_, TransportError>(|_| Ok(())),
            Err(TransportError::NoConnection)
        ));
        let duplicate = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        assert!(matches!(
            start_from_socket(duplicate, false),
            Err(TransportError::AlreadyStarted)
        ));

        let runtime = state::runtime().unwrap();
        let mut client = {
            let _enter = runtime.enter();
            Endpoint::client("127.0.0.1:0".parse().unwrap()).unwrap()
        };
        client.set_default_client_config(config::client_config().unwrap());
        let connect = runtime.spawn(async move {
            let connection = client
                .connect(address, config::SERVER_NAME)
                .unwrap()
                .await
                .unwrap();
            (client, connection)
        });
        assert!(
            accept_one(Duration::from_secs(5))
                .unwrap()
                .contains("handshake ok")
        );
        let (_client, connection) = runtime.block_on(connect).unwrap();
        assert!(
            state::with_connection::<_, TransportError>(|peer| {
                Ok(peer.remote_address().ip().is_loopback())
            })
            .unwrap()
        );
        assert!(stop_endpoint().unwrap().contains("connection_closed=true"));
        drop(connection);

        let server_socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let address = server_socket.local_addr().unwrap();
        let server = {
            let _enter = runtime.enter();
            Endpoint::new(
                EndpointConfig::default(),
                Some(config::server_config().unwrap()),
                server_socket,
                Arc::new(TokioRuntime),
            )
            .unwrap()
        };
        let accepting = runtime.spawn(async move {
            let connection = server.accept().await.unwrap().await.unwrap();
            (server, connection)
        });
        let socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        assert!(
            start_from_socket(socket, false)
                .unwrap()
                .contains("mode=client")
        );
        assert!(
            connect_to(&address.to_string())
                .unwrap()
                .contains("handshake ok")
        );
        let (_server, connection) = runtime.block_on(accepting).unwrap();
        assert!(stop_endpoint().unwrap().contains("connection_closed=true"));
        drop(connection);
        assert!(matches!(stop_endpoint(), Err(TransportError::NotStarted)));
    }
}
