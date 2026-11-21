//! Smoke test QUIC trên desktop — server/client tối giản cho PoC P2.
//!
//! Dùng socket UDP bình thường (không qua FD handover); phần FD handover
//! được test trên Android qua app. Chứng minh handshake QUIC LAN hoạt động
//! với cert tự sinh + client bỏ qua verify (`transport::insecure`).
//!
//! Cách chạy:
//!   cargo run --example quic_smoke -- server 0.0.0.0:45678
//!   cargo run --example quic_smoke -- client <ip_server>:45678

use std::net::UdpSocket;
use std::process::ExitCode;
use std::time::Duration;

use vishare_core::transport;

/// Timeout accept mặc định khi chờ client tới (con người bấm trên điện thoại).
const DEFAULT_ACCEPT_TIMEOUT: Duration = Duration::from_secs(120);

fn main() -> ExitCode {
    match run() {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<String, String> {
    let mut args = std::env::args().skip(1);
    let mode = args.next().ok_or_else(usage)?;
    let addr = args.next().ok_or_else(usage)?;

    match mode.as_str() {
        "server" => run_server(&addr),
        "client" => run_client(&addr),
        _ => Err(usage()),
    }
}

fn run_server(bind_addr: &str) -> Result<String, String> {
    let socket = UdpSocket::bind(bind_addr).map_err(|err| format!("bind {bind_addr}: {err}"))?;
    println!("{}", map_err(transport::start_from_socket(socket, true))?);
    let accepted = map_err(transport::accept_one(DEFAULT_ACCEPT_TIMEOUT))?;
    let stopped = map_err(transport::stop_endpoint())?;
    Ok(format!("{accepted}\n{stopped}"))
}

fn run_client(remote_addr: &str) -> Result<String, String> {
    let socket = UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, 0))
        .map_err(|err| format!("bind client socket: {err}"))?;
    println!("{}", map_err(transport::start_from_socket(socket, false))?);
    let connected = map_err(transport::connect_to(remote_addr))?;
    let stopped = map_err(transport::stop_endpoint())?;
    Ok(format!("{connected}\n{stopped}"))
}

fn map_err<T>(result: Result<T, transport::error::TransportError>) -> Result<T, String> {
    result.map_err(|err| format!("transport: {err}"))
}

fn usage() -> String {
    "usage: quic_smoke server <bind ip:port>\n       quic_smoke client <server ip:port>".to_owned()
}
