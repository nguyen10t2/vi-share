//! Các hàm export cho Kotlin — ủy quyền hoàn toàn cho `vishare-core`.

use std::time::Duration;

use vishare_core::transport;

use crate::error::FfiError;

/// Dựng `quinn::Endpoint` từ FD socket UDP do Kotlin bàn giao.
///
/// Sau khi gọi, Kotlin **không** được close socket (quyền sở hữu đã thuộc Rust).
/// Trả về chuỗi trạng thái để Kotlin log: fd, địa chỉ bind, endpoint.
#[uniffi::export]
pub fn start_endpoint(fd: i32, local_addr: String, server_mode: bool) -> Result<String, FfiError> {
    Ok(transport::start_from_fd(fd, &local_addr, server_mode)?)
}

/// Client: kết nối tới `remote_addr` (ip:port) và chờ handshake QUIC xong.
#[uniffi::export]
pub fn connect_to(remote_addr: String) -> Result<String, FfiError> {
    Ok(transport::connect_to(&remote_addr)?)
}

/// Server: chấp nhận 1 kết nối đến trong tối đa `timeout_secs` giây.
#[uniffi::export]
pub fn accept_one(timeout_secs: i64) -> Result<String, FfiError> {
    Ok(transport::accept_one(Duration::from_secs(
        timeout_secs as u64,
    ))?)
}

/// Tính SAS từ connection hiện hành với `sid`/`nonce` của lời mời pairing.
#[uniffi::export]
pub fn compute_sas(sid: Vec<u8>, nonce: Vec<u8>) -> Result<String, FfiError> {
    let sas = transport::state::with_connection(|connection| {
        vishare_core::pairing::export_sas(connection, &sid, &nonce)
    })?;
    Ok(sas)
}

/// Đóng connection + endpoint; socket/fd được đóng đúng 1 lần ở Rust.
#[uniffi::export]
pub fn stop_endpoint() -> Result<String, FfiError> {
    Ok(transport::stop_endpoint()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::UdpSocket;
    use std::os::fd::IntoRawFd;

    #[test]
    fn smoke_api_reports_invalid_and_unstarted_operations() {
        assert!(connect_to("invalid".into()).is_err());
        assert!(accept_one(0).is_err());
        assert!(compute_sas(vec![0; 16], vec![0; 16]).is_err());
        assert!(stop_endpoint().is_err());
        let socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        assert!(start_endpoint(socket.into_raw_fd(), "invalid".into(), true).is_err());
    }
}
