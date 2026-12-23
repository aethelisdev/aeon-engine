// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! TCP/LAN `AETP` Live Device Push sender implementing [`ae_uidesign::LivePushTransport`]
//! over `std::net::TcpStream` with optional localhost loopback server hosting for verification.

use ae_uidesign::{LivePushTransport, UiLivePushPayload, encode_live_push_frame};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::time::Duration;

pub use ae_ui::core::live_push::DEFAULT_LIVE_PUSH_PORT;

/// TCP/LAN implementation of [`LivePushTransport`] sending checksummed `AETP` frames.
pub struct TcpLivePushTransport {
    target_addr: SocketAddr,
    stream: Option<TcpStream>,
    connect_timeout: Duration,
}

impl TcpLivePushTransport {
    /// Creates a new transport targeting `target_addr`, connecting lazily on first send.
    #[must_use]
    pub const fn new(target_addr: SocketAddr) -> Self {
        Self {
            target_addr,
            stream: None,
            connect_timeout: Duration::from_secs(2),
        }
    }

    /// Resolves and connects immediately to `addr` (`host:port`).
    pub fn connect(addr: impl ToSocketAddrs, timeout: Duration) -> Result<Self, String> {
        let target_addr = addr
            .to_socket_addrs()
            .map_err(|e| e.to_string())?
            .next()
            .ok_or_else(|| "No socket address resolved for live push target".to_string())?;
        let stream =
            TcpStream::connect_timeout(&target_addr, timeout).map_err(|e| e.to_string())?;
        stream.set_nodelay(true).map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(Some(timeout))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            target_addr,
            stream: Some(stream),
            connect_timeout: timeout,
        })
    }

    /// Encodes and transmits a structured [`UiLivePushPayload`] over the TCP link.
    pub fn push_payload(&mut self, payload: &UiLivePushPayload) -> Result<(), String> {
        let frame = encode_live_push_frame(payload)?;
        self.send_frame(&frame)
    }

    /// Returns the configured peer socket address.
    #[must_use]
    pub const fn target_addr(&self) -> SocketAddr {
        self.target_addr
    }

    /// Drops any active TCP connection so the next send reconnects cleanly.
    pub fn disconnect(&mut self) {
        self.stream = None;
    }

    fn ensure_connected(&mut self) -> Result<&mut TcpStream, String> {
        if self.stream.is_none() {
            let stream = TcpStream::connect_timeout(&self.target_addr, self.connect_timeout)
                .map_err(|e| e.to_string())?;
            stream.set_nodelay(true).map_err(|e| e.to_string())?;
            stream
                .set_write_timeout(Some(self.connect_timeout))
                .map_err(|e| e.to_string())?;
            self.stream = Some(stream);
        }
        self.stream
            .as_mut()
            .ok_or_else(|| "TCP stream unavailable after connect".to_string())
    }
}

impl LivePushTransport for TcpLivePushTransport {
    fn send_frame(&mut self, frame: &[u8]) -> Result<(), String> {
        let stream = self.ensure_connected()?;
        if let Err(err) = ae_ui::core::live_push::write_live_push_frame_to(stream, frame) {
            self.stream = None;
            return Err(err);
        }
        Ok(())
    }
}

/// Binds a non-blocking LAN `TcpListener` on `addr` for editor-hosted push relay or tests.
pub fn bind_live_push_listener(addr: impl ToSocketAddrs) -> Result<TcpListener, String> {
    let listener = TcpListener::bind(addr).map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    Ok(listener)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_ui::core::live_push::read_live_push_frame_from;

    #[test]
    fn test_tcp_live_push_loopback_round_trip_and_invalid_frame_rejection() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");

        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().expect("accept");
            sock.set_read_timeout(Some(Duration::from_secs(2)))
                .expect("read timeout");
            read_live_push_frame_from(&mut sock)
        });

        let payload = UiLivePushPayload {
            revision: 42,
            virtual_path: "Content/ui/main_hud.aeuitree".to_string(),
            body_json: "{\"title\":\"Ready\"}".to_string(),
        };
        let mut sender =
            TcpLivePushTransport::connect(addr, Duration::from_secs(2)).expect("connect");
        sender.push_payload(&payload).expect("push");

        let received = server.join().expect("server thread").expect("decode");
        assert_eq!(received, payload);

        // Negative case: invalid header fails fast without writing malformed bytes.
        assert!(sender.send_frame(b"BAD!").is_err());
    }
}
