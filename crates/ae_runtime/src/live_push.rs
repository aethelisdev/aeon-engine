// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Non-blocking TCP/LAN `AETP` hot-reload receiver for standalone runtime players.
//!
//! Accepts connections from `ae_editor_app`'s `TcpLivePushTransport`, validates framed `AETP`
//! payloads via [`ae_ui::core::live_push::read_live_push_frame_from`], and queues accepted
//! updates for frame-boundary application without stalling rendering.

use ae_ui::core::live_push::{UiLivePushPayload, read_live_push_frame_from};
use std::io::ErrorKind;
use std::net::{SocketAddr, TcpListener, ToSocketAddrs};
use std::time::Duration;

pub use ae_ui::core::live_push::DEFAULT_LIVE_PUSH_PORT;

/// Non-blocking TCP listener draining validated [`UiLivePushPayload`] hot-reload packets.
pub struct TcpLivePushReceiver {
    listener: TcpListener,
    local_addr: SocketAddr,
    pending: Vec<UiLivePushPayload>,
    read_timeout: Duration,
}

impl TcpLivePushReceiver {
    /// Binds a non-blocking TCP listener on `addr` (pass `"127.0.0.1:0"` for ephemeral tests).
    pub fn bind(addr: impl ToSocketAddrs) -> Result<Self, String> {
        let listener = TcpListener::bind(addr).map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let local_addr = listener.local_addr().map_err(|e| e.to_string())?;
        Ok(Self {
            listener,
            local_addr,
            pending: Vec::new(),
            read_timeout: Duration::from_millis(250),
        })
    }

    /// Returns the bound local socket address (useful for logging and ephemeral-port tests).
    #[must_use]
    pub const fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Polls any pending incoming TCP connections, reads framed `AETP` payloads, and appends
    /// valid updates into the internal queue. Returns the number of newly accepted payloads.
    pub fn poll_incoming(&mut self) -> usize {
        let mut received = 0usize;
        loop {
            match self.listener.accept() {
                Ok((mut stream, _peer)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(self.read_timeout));
                    while let Ok(payload) = read_live_push_frame_from(&mut stream) {
                        self.pending.push(payload);
                        received += 1;
                    }
                }
                Err(err) if err.kind() == ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }
        received
    }

    /// Drains all validated [`UiLivePushPayload`] frames received since the last call.
    pub fn drain_payloads(&mut self) -> Vec<UiLivePushPayload> {
        std::mem::take(&mut self.pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_ui::core::live_push::{encode_live_push_frame, write_live_push_frame_to};
    use std::io::Write;
    use std::net::TcpStream;

    #[test]
    fn test_receiver_accepts_valid_aetp_and_rejects_corrupt_stream() {
        let mut receiver = TcpLivePushReceiver::bind("127.0.0.1:0").expect("bind receiver");
        let addr = receiver.local_addr();

        let payload = UiLivePushPayload {
            revision: 3,
            virtual_path: "Content/ui/pause.aeuitree".to_string(),
            body_json: "{\"ok\":true}".to_string(),
        };
        let frame = encode_live_push_frame(&payload).expect("encode");
        let mut client = TcpStream::connect(addr).expect("connect");
        write_live_push_frame_to(&mut client, &frame).expect("write");
        drop(client);

        let mut bad_client = TcpStream::connect(addr).expect("connect bad");
        bad_client
            .write_all(b"NOT_AETP_HEADER!")
            .expect("write bad");
        drop(bad_client);

        let mut count = 0usize;
        for _ in 0..2000 {
            count += receiver.poll_incoming();
            if count >= 1 {
                break;
            }
            std::thread::yield_now();
        }
        assert_eq!(count, 1);
        let drained = receiver.drain_payloads();
        assert_eq!(drained, vec![payload]);
        assert!(receiver.drain_payloads().is_empty());
    }
}
