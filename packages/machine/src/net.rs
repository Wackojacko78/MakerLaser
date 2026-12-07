//! Network links to a controller that speaks the GRBL protocol over Wi-Fi (FluidNC):
//! a WebSocket (FluidNC's usual port 81) or raw TCP / Telnet (port 23).
//!
//! Written with the standard library only, so no new crates are needed:
//! * a minimal WebSocket client (RFC 6455): the opening handshake, masked text frames out,
//!   text / binary / ping / close frames in;
//! * a line buffer, so the GRBL protocol code in `grbl.rs` sees the same `read_line` it
//!   gets from a serial port;
//! * a quiet-link check: after [`PROBE_AFTER`] with nothing heard, a `?` status request is
//!   sent; if that is not answered within [`LOST_AFTER`], the link is treated as lost
//!   (Wi-Fi dropped, controller switched off), so a job stops with an error instead of
//!   waiting for many minutes.

use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::error::{MachineError, Result};
use crate::grbl::{lock, ByteSink, Link, SharedWriter};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(4);
const READ_TIMEOUT: Duration = Duration::from_millis(100);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// Used while throwing away what has already arrived, so that does not wait long.
const DRAIN_TIMEOUT: Duration = Duration::from_millis(2);
/// With nothing heard for this long, ask the controller for a status report.
pub(crate) const PROBE_AFTER: Duration = Duration::from_secs(3);
/// With a status request unanswered for this long, the link is treated as lost.
pub(crate) const LOST_AFTER: Duration = Duration::from_secs(8);
/// Nothing FluidNC sends comes close to this; a bigger frame means the data is not WebSocket.
const MAX_FRAME_BYTES: u64 = 1 << 20;

pub(crate) const OP_CONTINUATION: u8 = 0x0;
pub(crate) const OP_TEXT: u8 = 0x1;
pub(crate) const OP_BINARY: u8 = 0x2;
pub(crate) const OP_CLOSE: u8 = 0x8;
pub(crate) const OP_PING: u8 = 0x9;
pub(crate) const OP_PONG: u8 = 0xA;

/// How to reach a network controller.
///
/// The serialized names deliberately match `ConnectionKind` in `makerlaser-common`
/// (`"websocket"` / `"telnet"`): the discovery report is fed straight into the front end's
/// saved connection settings. Serde's snake_case would turn `WebSocket` into `"web_socket"`,
/// which the UI does not recognise as a network connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum NetProtocol {
    #[serde(rename = "websocket")]
    WebSocket,
    #[serde(rename = "telnet")]
    Telnet,
}

impl NetProtocol {
    /// FluidNC's usual ports: the WebSocket port is the HTTP port plus one; Telnet is 23.
    pub fn default_port(self) -> u16 {
        match self {
            NetProtocol::WebSocket => 81,
            NetProtocol::Telnet => 23,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            NetProtocol::WebSocket => "WebSocket",
            NetProtocol::Telnet => "Telnet",
        }
    }
}

// ---------------------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------------------

/// Random numbers for the WebSocket key and frame masks. These only have to vary; they
/// are not a security measure on a local link.
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Rng(nanos | 1)
    }

    pub(crate) fn next_u32(&mut self) -> u32 {
        // xorshift64
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 32) as u32
    }
}

pub(crate) fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// FluidNC's web interface messages, sent on the same WebSocket as the GRBL replies. They
/// are not GRBL output and must not reach the protocol code.
pub(crate) fn is_webui_message(text: &str) -> bool {
    let t = text.trim_start();
    ["PING:", "CURRENT_ID:", "ACTIVE_ID:", "DHT:"]
        .iter()
        .any(|p| t.starts_with(p))
}

/// Adds a WebSocket text frame to the line buffer, dropping FluidNC web interface messages.
///
/// FluidNC can put a WebUI message and a GRBL reply in the same text frame, so the filter is
/// applied line by line: dropping a whole frame that merely starts with `CURRENT_ID:` would
/// also throw away the `ok` or status report after it. A trailing fragment without a newline
/// is kept unless it is itself a complete WebUI message.
fn append_text_payload(text: &mut Vec<u8>, payload: &[u8]) {
    let mut start = 0;
    while let Some(offset) = payload[start..].iter().position(|&b| b == b'\n') {
        let end = start + offset + 1;
        let line = &payload[start..end];
        if !is_webui_message(&String::from_utf8_lossy(line)) {
            text.extend_from_slice(line);
        }
        start = end;
    }
    let rest = &payload[start..];
    if !rest.is_empty() && !is_webui_message(&String::from_utf8_lossy(rest)) {
        text.extend_from_slice(rest);
    }
}

// ---------------------------------------------------------------------------------------
// WebSocket framing
// ---------------------------------------------------------------------------------------

/// One frame from the client. Client frames must be masked (RFC 6455 section 5.3).
pub(crate) fn encode_frame(opcode: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let len = payload.len();
    let mut out = Vec::with_capacity(len + 14);
    out.push(0x80 | (opcode & 0x0F)); // FIN, one frame per message
    if len < 126 {
        out.push(0x80 | len as u8);
    } else if len <= 0xFFFF {
        out.push(0x80 | 126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(0x80 | 127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(&mask);
    out.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Frame {
    pub opcode: u8,
    pub payload: Vec<u8>,
}

/// Collects bytes from the socket and hands out whole frames. A frame split across reads
/// waits until the rest arrives.
#[derive(Default)]
pub(crate) struct FrameDecoder {
    buf: Vec<u8>,
}

impl FrameDecoder {
    pub(crate) fn feed(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    pub(crate) fn next_frame(&mut self) -> Result<Option<Frame>> {
        let b = &self.buf;
        if b.len() < 2 {
            return Ok(None);
        }
        let opcode = b[0] & 0x0F;
        let masked = b[1] & 0x80 != 0;
        let mut len = (b[1] & 0x7F) as u64;
        let mut pos = 2usize;
        if len == 126 {
            if b.len() < 4 {
                return Ok(None);
            }
            len = u16::from_be_bytes([b[2], b[3]]) as u64;
            pos = 4;
        } else if len == 127 {
            if b.len() < 10 {
                return Ok(None);
            }
            let mut eight = [0u8; 8];
            eight.copy_from_slice(&b[2..10]);
            len = u64::from_be_bytes(eight);
            pos = 10;
        }
        if len > MAX_FRAME_BYTES {
            return Err(MachineError::Network(format!(
                "The machine sent a {len}-byte WebSocket frame, which is far bigger than a controller sends. Check that the port is the controller's WebSocket port."
            )));
        }
        let mask = if masked {
            if b.len() < pos + 4 {
                return Ok(None);
            }
            let m = [b[pos], b[pos + 1], b[pos + 2], b[pos + 3]];
            pos += 4;
            Some(m)
        } else {
            None
        };
        let len = len as usize;
        if b.len() < pos + len {
            return Ok(None);
        }
        let mut payload = b[pos..pos + len].to_vec();
        if let Some(m) = mask {
            for (i, v) in payload.iter_mut().enumerate() {
                *v ^= m[i % 4];
            }
        }
        self.buf.drain(..pos + len);
        Ok(Some(Frame { opcode, payload }))
    }
}

pub(crate) fn handshake_request(host: &str, port: u16, key: &str) -> String {
    format!(
        "GET / HTTP/1.1\r\nHost: {host}:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: arduino\r\n\r\n"
    )
}

/// The server must answer `HTTP/1.1 101 Switching Protocols`.
pub(crate) fn check_handshake_response(head: &str) -> Result<()> {
    let status = head.lines().next().unwrap_or("").trim();
    if status.split_whitespace().nth(1) == Some("101") {
        Ok(())
    } else {
        Err(MachineError::Network(format!(
            "The machine did not accept a WebSocket connection (it answered \"{status}\"). Check the port: FluidNC normally uses 81, but 80 on FluidNC 4.0.0 and 4.0.1."
        )))
    }
}

fn header_end(b: &[u8]) -> Option<usize> {
    b.windows(4).position(|w| w == b"\r\n\r\n")
}

/// Runs the opening handshake and returns any bytes that arrived after the headers (the
/// start of the first frames).
fn websocket_handshake(
    stream: &mut TcpStream,
    host: &str,
    port: u16,
    rng: &mut Rng,
    handshake_timeout: Duration,
) -> Result<Vec<u8>> {
    let mut key = [0u8; 16];
    for c in key.chunks_mut(4) {
        c.copy_from_slice(&rng.next_u32().to_be_bytes());
    }
    stream.write_all(handshake_request(host, port, &base64(&key)).as_bytes())?;

    let deadline = Instant::now() + handshake_timeout;
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        if let Some(end) = header_end(&buf) {
            let head = String::from_utf8_lossy(&buf[..end]).to_string();
            check_handshake_response(&head)?;
            return Ok(buf[end + 4..].to_vec());
        }
        if Instant::now() >= deadline || buf.len() > 16 * 1024 {
            return Err(MachineError::Network(format!(
                "{host}:{port} accepted the connection but did not answer as a WebSocket. Check the port: FluidNC normally uses 81, but 80 on FluidNC 4.0.0 and 4.0.1."
            )));
        }
        match stream.read(&mut chunk) {
            Ok(0) => {
                return Err(MachineError::Network(format!(
                    "{host}:{port} closed the connection during the WebSocket handshake. Another program may already be connected, or the port may be wrong."
                )))
            }
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {}
            Err(e) => return Err(MachineError::Io(e)),
        }
    }
}

// ---------------------------------------------------------------------------------------
// Writers (shared with the real-time handle, so STOP works while a job is streaming)
// ---------------------------------------------------------------------------------------

struct TcpSink(TcpStream);

impl ByteSink for TcpSink {
    fn send_bytes(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.0.write_all(bytes)
    }
}

struct WebSocketSink {
    stream: TcpStream,
    rng: Rng,
}

impl WebSocketSink {
    fn frame(&mut self, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
        let mask = self.rng.next_u32().to_be_bytes();
        self.stream.write_all(&encode_frame(opcode, payload, mask))
    }
}

impl ByteSink for WebSocketSink {
    fn send_bytes(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        // G-code and the real-time characters MakerLaser uses (? ! ~ and 0x18) are all
        // ASCII, so they go as text, as FluidNC's own web interface sends them.
        let opcode = if std::str::from_utf8(bytes).is_ok() {
            OP_TEXT
        } else {
            OP_BINARY
        };
        self.frame(opcode, bytes)
    }

    fn pong(&mut self, payload: &[u8]) -> std::io::Result<()> {
        self.frame(OP_PONG, payload)
    }

    fn close(&mut self) -> std::io::Result<()> {
        self.frame(OP_CLOSE, &1000u16.to_be_bytes())
    }
}

// ---------------------------------------------------------------------------------------
// The link
// ---------------------------------------------------------------------------------------

pub(crate) struct NetLink {
    protocol: NetProtocol,
    address: String,
    writer: SharedWriter,
    reader: TcpStream,
    decoder: FrameDecoder,
    /// Received text not yet split into lines.
    text: Vec<u8>,
    last_heard: Instant,
    /// When an unanswered status request was sent to check a quiet link.
    probe_sent: Option<Instant>,
    closed: bool,
}

impl NetLink {
    /// Connects and, for a WebSocket, runs the handshake. `port` 0 means the usual port.
    pub(crate) fn connect(protocol: NetProtocol, host: &str, port: u16) -> Result<NetLink> {
        Self::connect_with_timeouts(protocol, host, port, CONNECT_TIMEOUT, HANDSHAKE_TIMEOUT)
    }

    /// The same connection with shorter limits, for discovery's many quick probes.
    pub(crate) fn connect_with_timeouts(
        protocol: NetProtocol,
        host: &str,
        port: u16,
        connect_timeout: Duration,
        handshake_timeout: Duration,
    ) -> Result<NetLink> {
        let host = host.trim();
        let port = if port == 0 {
            protocol.default_port()
        } else {
            port
        };
        let address = format!("{host}:{port}");

        let addrs: Vec<SocketAddr> = (host, port)
            .to_socket_addrs()
            .map_err(|e| {
                MachineError::Network(format!(
                    "Could not find {host} on the network ({e}). Check the address, or use the laser's IP address instead of its name."
                ))
            })?
            .collect();
        let mut last_error: Option<std::io::Error> = None;
        let mut connected: Option<TcpStream> = None;
        for a in &addrs {
            match TcpStream::connect_timeout(a, connect_timeout) {
                Ok(s) => {
                    connected = Some(s);
                    break;
                }
                Err(e) => last_error = Some(e),
            }
        }
        let mut stream = connected.ok_or_else(|| {
            let why = last_error
                .map(|e| e.to_string())
                .unwrap_or_else(|| "no address found".to_string());
            MachineError::Network(format!(
                "Could not reach {address} ({why}). Check the laser is switched on and on the same Wi-Fi network as this computer, and check the address and port."
            ))
        })?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(READ_TIMEOUT))?;
        stream.set_write_timeout(Some(WRITE_TIMEOUT))?;

        let mut rng = Rng::new();
        let mut decoder = FrameDecoder::default();
        if protocol == NetProtocol::WebSocket {
            let leftover =
                websocket_handshake(&mut stream, host, port, &mut rng, handshake_timeout)?;
            decoder.feed(&leftover);
        }

        let reader = stream.try_clone()?;
        let sink: Box<dyn ByteSink> = match protocol {
            NetProtocol::WebSocket => Box::new(WebSocketSink { stream, rng }),
            NetProtocol::Telnet => Box::new(TcpSink(stream)),
        };
        let mut link = NetLink {
            protocol,
            address,
            writer: Arc::new(Mutex::new(sink)),
            reader,
            decoder,
            text: Vec::new(),
            last_heard: Instant::now(),
            probe_sent: None,
            closed: false,
        };
        // Frames that arrived with the handshake answer.
        link.absorb(&[])?;
        Ok(link)
    }

    pub(crate) fn address(&self) -> &str {
        &self.address
    }

    pub(crate) fn writer(&self) -> SharedWriter {
        self.writer.clone()
    }

    /// Takes the next whole line, skipping blank lines and FluidNC web interface messages.
    fn take_line(&mut self) -> Option<String> {
        while let Some(pos) = self.text.iter().position(|&b| b == b'\n') {
            let raw: Vec<u8> = self.text.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&raw).trim().to_string();
            if line.is_empty() || is_webui_message(&line) {
                continue;
            }
            return Some(line);
        }
        None
    }

    /// Adds received bytes. For a WebSocket, unpacks whole frames: text and binary go to the
    /// line buffer, a ping is answered, a close ends the link.
    fn absorb(&mut self, bytes: &[u8]) -> Result<()> {
        match self.protocol {
            NetProtocol::Telnet => self.text.extend_from_slice(bytes),
            NetProtocol::WebSocket => {
                self.decoder.feed(bytes);
                while let Some(frame) = self.decoder.next_frame()? {
                    match frame.opcode {
                        OP_TEXT => append_text_payload(&mut self.text, &frame.payload),
                        OP_BINARY | OP_CONTINUATION => self.text.extend_from_slice(&frame.payload),
                        OP_PING => {
                            lock(&self.writer)?.pong(&frame.payload)?;
                        }
                        OP_CLOSE => self.closed = true,
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    }

    /// One read from the socket. Returns the number of bytes read (0 when nothing arrived
    /// within the read timeout).
    fn fill(&mut self) -> Result<usize> {
        let mut chunk = [0u8; 4096];
        match self.reader.read(&mut chunk) {
            Ok(0) => {
                self.closed = true;
                Err(MachineError::Disconnected)
            }
            Ok(n) => {
                self.last_heard = Instant::now();
                self.probe_sent = None;
                self.absorb(&chunk[..n])?;
                Ok(n)
            }
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => Ok(0),
            Err(e) => {
                self.closed = true;
                Err(MachineError::Io(e))
            }
        }
    }

    /// Checks a quiet link: asks for a status report, and gives up if it is not answered.
    fn check_quiet_link(&mut self) -> Result<()> {
        if let Some(sent) = self.probe_sent {
            if sent.elapsed() >= LOST_AFTER {
                self.closed = true;
                return Err(MachineError::Network(format!(
                    "Lost the connection to {}: the controller stopped answering. Check the Wi-Fi and the laser's power.",
                    self.address
                )));
            }
        } else if self.last_heard.elapsed() >= PROBE_AFTER {
            lock(&self.writer)?.send_bytes(b"?")?;
            self.probe_sent = Some(Instant::now());
        }
        Ok(())
    }
}

impl Link for NetLink {
    fn send(&mut self, bytes: &[u8]) -> Result<()> {
        if self.closed {
            return Err(MachineError::Disconnected);
        }
        lock(&self.writer)?.send_bytes(bytes)?;
        Ok(())
    }

    fn read_line(&mut self) -> Result<Option<String>> {
        if let Some(line) = self.take_line() {
            return Ok(Some(line));
        }
        if self.closed {
            return Err(MachineError::Disconnected);
        }
        let got = self.fill()?;
        if let Some(line) = self.take_line() {
            return Ok(Some(line));
        }
        if self.closed {
            return Err(MachineError::Disconnected);
        }
        if got == 0 {
            self.check_quiet_link()?;
        }
        Ok(None)
    }

    fn discard_pending(&mut self) {
        let _ = self.reader.set_read_timeout(Some(DRAIN_TIMEOUT));
        for _ in 0..64 {
            match self.fill() {
                Ok(n) if n > 0 => continue,
                _ => break,
            }
        }
        let _ = self.reader.set_read_timeout(Some(READ_TIMEOUT));
        // Whole WebSocket frames have been unpacked; only the decoded text is thrown away,
        // so a frame that is half received stays intact.
        self.text.clear();
    }

    fn is_open(&self) -> bool {
        !self.closed
    }
}

impl Drop for NetLink {
    fn drop(&mut self) {
        if let Ok(mut w) = self.writer.lock() {
            let _ = w.close();
        }
        let _ = self.reader.shutdown(Shutdown::Both);
    }
}

// ---------------------------------------------------------------------------------------
// Tests: pure framing tests, plus fake FluidNC servers on 127.0.0.1
// ---------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::Controller;
    use crate::grbl::GrblController;
    use crate::job_control::JobControl;
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::thread;

    #[test]
    fn base64_matches_rfc_4648() {
        for (input, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(input.as_bytes()), expected, "{input:?}");
        }
        assert_eq!(base64(&[0u8; 16]).len(), 24);
    }

    #[test]
    fn a_client_frame_is_masked_and_decodes_back() {
        let mask = [0x37, 0xfa, 0x21, 0x3d];
        let frame = encode_frame(OP_TEXT, b"Hello", mask);
        // RFC 6455 section 5.7: a single-frame masked text message "Hello".
        assert_eq!(
            frame,
            vec![0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58]
        );
        let mut d = FrameDecoder::default();
        d.feed(&frame);
        assert_eq!(
            d.next_frame().unwrap(),
            Some(Frame {
                opcode: OP_TEXT,
                payload: b"Hello".to_vec()
            })
        );
        assert_eq!(d.next_frame().unwrap(), None);
    }

    #[test]
    fn long_frames_use_the_extended_lengths() {
        for len in [125usize, 126, 300, 65535, 65536, 70000] {
            let payload = vec![b'a'; len];
            let frame = encode_frame(OP_BINARY, &payload, [1, 2, 3, 4]);
            let mut d = FrameDecoder::default();
            d.feed(&frame);
            let f = d.next_frame().unwrap().expect("a whole frame");
            assert_eq!(f.payload.len(), len);
            assert!(f.payload.iter().all(|&b| b == b'a'));
        }
    }

    fn server_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![0x80 | opcode];
        let len = payload.len();
        if len < 126 {
            out.push(len as u8);
        } else {
            out.push(126);
            out.extend_from_slice(&(len as u16).to_be_bytes());
        }
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn frames_split_across_reads_wait_for_the_rest() {
        let mut bytes = server_frame(OP_BINARY, b"ok\r\n");
        bytes.extend(server_frame(OP_BINARY, b"<Idle|MPos:0,0,0>\r\n"));
        let mut d = FrameDecoder::default();
        let mut frames = Vec::new();
        for b in bytes {
            d.feed(&[b]);
            while let Some(f) = d.next_frame().unwrap() {
                frames.push(f.payload);
            }
        }
        assert_eq!(
            frames,
            vec![b"ok\r\n".to_vec(), b"<Idle|MPos:0,0,0>\r\n".to_vec()]
        );
    }

    #[test]
    fn a_huge_frame_is_refused() {
        let mut d = FrameDecoder::default();
        let mut bytes = vec![0x82, 127];
        bytes.extend_from_slice(&(u64::MAX).to_be_bytes());
        d.feed(&bytes);
        assert!(d.next_frame().is_err());
    }

    #[test]
    fn handshake_answers_are_checked() {
        assert!(
            check_handshake_response("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket")
                .is_ok()
        );
        let e = check_handshake_response("HTTP/1.1 404 Not Found").unwrap_err();
        assert!(e.to_string().contains("404"), "{e}");
        let req = handshake_request("fluidnc.local", 81, "abc");
        assert!(req.starts_with("GET / HTTP/1.1\r\n"));
        assert!(req.contains("Upgrade: websocket\r\n"));
        assert!(req.contains("Sec-WebSocket-Version: 13\r\n"));
        assert!(req.ends_with("\r\n\r\n"));
    }

    #[test]
    fn web_interface_messages_are_recognised() {
        assert!(is_webui_message("CURRENT_ID:0"));
        assert!(is_webui_message("ACTIVE_ID:1"));
        assert!(is_webui_message("PING:5000:5000"));
        assert!(!is_webui_message("ok"));
        assert!(!is_webui_message("<Idle|MPos:0.000,0.000,0.000>"));
        assert!(!is_webui_message("[MSG:INFO: Connected]"));
    }

    #[test]
    fn a_bundled_webui_text_frame_keeps_the_grbl_lines_after_it() {
        let mut text = Vec::new();
        append_text_payload(
            &mut text,
            b"CURRENT_ID:0\nok\r\n<Idle|MPos:1.000,2.000,0.000>\r\n",
        );
        assert_eq!(
            String::from_utf8(text).unwrap(),
            "ok\r\n<Idle|MPos:1.000,2.000,0.000>\r\n"
        );
    }

    #[test]
    fn a_final_webui_message_without_a_newline_is_still_dropped() {
        let mut text = Vec::new();
        append_text_payload(&mut text, b"ok\r\nPING:5000:5000");
        assert_eq!(std::str::from_utf8(&text).unwrap(), "ok\r\n");

        text.clear();
        append_text_payload(&mut text, b"CURRENT_ID:0");
        assert!(text.is_empty());
    }

    #[test]
    fn a_partial_grbl_line_is_kept_until_the_next_frame_completes_it() {
        let mut text = Vec::new();
        append_text_payload(&mut text, b"<Idle|MPos:1.0");
        append_text_payload(&mut text, b"00,2.000,0.000>\r\n");
        assert_eq!(
            String::from_utf8(text).unwrap(),
            "<Idle|MPos:1.000,2.000,0.000>\r\n"
        );
    }

    // ---- fake FluidNC servers ----

    /// What the fake controller received, for the test to check.
    #[derive(Debug, Default)]
    struct Seen {
        lines: Vec<String>,
        realtime: Vec<u8>,
        pong: bool,
    }

    /// GRBL replies to one chunk of text the client sent: `?` gets a status report, `!`
    /// `~` and 0x18 are recorded, every whole line gets `ok`.
    fn answer(text: &str, pending: &mut String, seen: &mut Seen) -> Vec<String> {
        let mut replies = Vec::new();
        for ch in text.chars() {
            match ch {
                '?' => replies.push("<Idle|MPos:1.000,2.000,0.000|FS:0,0>\r\n".to_string()),
                '!' | '~' | '\u{18}' => seen.realtime.push(ch as u8),
                '\n' => {
                    seen.lines.push(pending.trim().to_string());
                    pending.clear();
                    replies.push("ok\r\n".to_string());
                }
                c => pending.push(c),
            }
        }
        replies
    }

    fn spawn_websocket_server() -> (u16, mpsc::Receiver<Seen>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 2048];
            while header_end(&buf).is_none() {
                let n = s.read(&mut chunk).unwrap();
                assert!(n > 0, "client closed during handshake");
                buf.extend_from_slice(&chunk[..n]);
            }
            let request = String::from_utf8_lossy(&buf).to_string();
            assert!(request.contains("Upgrade: websocket"), "{request}");
            s.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: x\r\nSec-WebSocket-Protocol: arduino\r\n\r\n").unwrap();
            // FluidNC's web interface greeting, then a ping, both before any GRBL output.
            s.write_all(&server_frame(OP_TEXT, b"CURRENT_ID:0"))
                .unwrap();
            s.write_all(&server_frame(OP_PING, b"hi")).unwrap();

            let mut seen = Seen::default();
            let mut pending = String::new();
            let mut decoder = FrameDecoder::default();
            loop {
                let n = match s.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                decoder.feed(&chunk[..n]);
                let mut closed = false;
                while let Some(f) = decoder.next_frame().unwrap() {
                    match f.opcode {
                        OP_TEXT | OP_BINARY => {
                            let text = String::from_utf8_lossy(&f.payload).to_string();
                            for r in answer(&text, &mut pending, &mut seen) {
                                // Split a reply across two frames to test the line buffer.
                                let (a, b) = r.as_bytes().split_at(r.len() / 2);
                                s.write_all(&server_frame(OP_BINARY, a)).unwrap();
                                s.write_all(&server_frame(OP_BINARY, b)).unwrap();
                            }
                        }
                        OP_PONG => seen.pong = f.payload == b"hi",
                        OP_CLOSE => closed = true,
                        _ => {}
                    }
                }
                if closed {
                    break;
                }
            }
            tx.send(seen).unwrap();
        });
        (port, rx)
    }

    fn spawn_telnet_server() -> (u16, mpsc::Receiver<Seen>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut seen = Seen::default();
            let mut pending = String::new();
            let mut chunk = [0u8; 2048];
            loop {
                let n = match s.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let text = String::from_utf8_lossy(&chunk[..n]).to_string();
                for r in answer(&text, &mut pending, &mut seen) {
                    s.write_all(r.as_bytes()).unwrap();
                }
            }
            tx.send(seen).unwrap();
        });
        (port, rx)
    }

    /// Accepts the handshake, then sends a WebSocket close frame after a short delay.
    fn spawn_websocket_closer() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 2048];
            while header_end(&buf).is_none() {
                let n = s.read(&mut chunk).unwrap();
                assert!(n > 0, "client closed during handshake");
                buf.extend_from_slice(&chunk[..n]);
            }
            s.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: x\r\nSec-WebSocket-Protocol: arduino\r\n\r\n").unwrap();
            thread::sleep(Duration::from_millis(50));
            s.write_all(&server_frame(OP_CLOSE, &1000u16.to_be_bytes()))
                .unwrap();
            thread::sleep(Duration::from_millis(100));
        });
        port
    }

    /// Answers one status request, then sends a close frame and goes away.
    fn spawn_websocket_server_then_close() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 2048];
            while header_end(&buf).is_none() {
                let n = s.read(&mut chunk).unwrap();
                assert!(n > 0, "client closed during handshake");
                buf.extend_from_slice(&chunk[..n]);
            }
            s.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: x\r\nSec-WebSocket-Protocol: arduino\r\n\r\n").unwrap();
            let mut decoder = FrameDecoder::default();
            loop {
                let n = match s.read(&mut chunk) {
                    Ok(0) | Err(_) => return,
                    Ok(n) => n,
                };
                decoder.feed(&chunk[..n]);
                let mut answered = false;
                while let Some(f) = decoder.next_frame().unwrap() {
                    if matches!(f.opcode, OP_TEXT | OP_BINARY)
                        && String::from_utf8_lossy(&f.payload).contains('?')
                    {
                        s.write_all(&server_frame(OP_TEXT, b"<Idle|MPos:0,0,0>\r\n"))
                            .unwrap();
                        answered = true;
                    }
                }
                if answered {
                    break;
                }
            }
            s.write_all(&server_frame(OP_CLOSE, &1000u16.to_be_bytes()))
                .unwrap();
            thread::sleep(Duration::from_millis(200));
        });
        port
    }

    fn exercise(protocol: NetProtocol, port: u16) {
        let mut grbl = GrblController::new();
        grbl.connect_network(protocol, "127.0.0.1", port).unwrap();
        assert!(grbl.is_connected());

        let status = grbl.query_status().unwrap();
        assert_eq!(status.state, crate::status::MachineState::Idle);

        grbl.jog(5.0, -2.5, 3000.0).unwrap();
        let control = JobControl::new();
        let replies = grbl.send_command("$I", &control).unwrap();
        assert!(replies.is_empty(), "{replies:?}");

        let program: Vec<String> = (0..40).map(|i| format!("G1 X{i} Y{i} F1000")).collect();
        let mut done = 0;
        grbl.run_program(&program, &control, &mut |e| {
            if let crate::job_control::JobEvent::Progress { done: d, .. } = e {
                done = d;
            }
        })
        .unwrap();
        assert_eq!(done, 40);

        let rt = grbl.realtime_handle().expect("a real-time handle");
        rt.pause().unwrap();
        rt.resume().unwrap();
        rt.stop().unwrap();
        // Give the bytes time to arrive before the link closes.
        thread::sleep(Duration::from_millis(100));
        grbl.disconnect().unwrap();
        assert!(!grbl.is_connected());
    }

    fn check_seen(seen: &Seen) {
        assert!(
            seen.lines
                .iter()
                .any(|l| l.starts_with("$J=G91 G21 X5.000 Y-2.500")),
            "{:?}",
            seen.lines
        );
        assert!(seen.lines.iter().any(|l| l == "$I"));
        assert!(seen.lines.iter().any(|l| l == "G1 X39 Y39 F1000"));
        assert_eq!(seen.realtime, vec![b'!', b'~', 0x18]);
    }

    #[test]
    fn a_fake_fluidnc_over_websocket_connects_jogs_runs_and_stops() {
        let (port, rx) = spawn_websocket_server();
        exercise(NetProtocol::WebSocket, port);
        let seen = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        check_seen(&seen);
        assert!(seen.pong, "the ping was not answered");
    }

    #[test]
    fn a_fake_fluidnc_over_telnet_connects_jogs_runs_and_stops() {
        let (port, rx) = spawn_telnet_server();
        exercise(NetProtocol::Telnet, port);
        let seen = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        check_seen(&seen);
    }

    #[test]
    fn a_healthy_network_link_reports_connected() {
        let (port, rx) = spawn_telnet_server();
        let mut grbl = GrblController::new();
        grbl.connect_network(NetProtocol::Telnet, "127.0.0.1", port)
            .unwrap();
        assert!(grbl.is_connected());
        grbl.disconnect().unwrap();
        let _ = rx.recv_timeout(Duration::from_secs(5));
    }

    #[test]
    fn a_network_link_reports_closed_after_eof() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            drop(s);
        });

        let mut link = NetLink::connect(NetProtocol::Telnet, "127.0.0.1", port).unwrap();
        assert!(link.is_open());
        let err = link.read_line().unwrap_err();
        assert!(matches!(err, MachineError::Disconnected));
        assert!(!link.is_open());
        handle.join().unwrap();
    }

    #[test]
    fn a_websocket_close_frame_reports_the_link_closed() {
        let port = spawn_websocket_closer();
        let mut link = NetLink::connect(NetProtocol::WebSocket, "127.0.0.1", port).unwrap();
        assert!(link.is_open());
        let err = loop {
            match link.read_line() {
                Ok(_) => continue,
                Err(e) => break e,
            }
        };
        assert!(matches!(err, MachineError::Disconnected));
        assert!(!link.is_open());
    }

    #[test]
    fn a_closed_network_link_does_not_block_a_later_connection() {
        let first = spawn_websocket_server_then_close();
        let mut grbl = GrblController::new();
        grbl.connect_network(NetProtocol::WebSocket, "127.0.0.1", first)
            .unwrap();

        // Reading forces the pending close frame to be seen.
        let deadline = Instant::now() + Duration::from_secs(5);
        while grbl.is_connected() && Instant::now() < deadline {
            let _ = grbl.query_status();
        }
        assert!(
            !grbl.is_connected(),
            "a closed link must report disconnected"
        );

        let (second, rx) = spawn_websocket_server();
        grbl.connect_network(NetProtocol::WebSocket, "127.0.0.1", second)
            .unwrap();
        assert!(grbl.is_connected(), "a new link must replace the stale one");
        assert_eq!(
            grbl.query_status().unwrap().state,
            crate::status::MachineState::Idle
        );
        grbl.disconnect().unwrap();
        let _ = rx.recv_timeout(Duration::from_secs(5));
    }

    #[test]
    fn nothing_listening_gives_a_plain_message() {
        // Bind then drop to find a port that is (almost certainly) closed.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut grbl = GrblController::new();
        let e = grbl
            .connect_network(NetProtocol::Telnet, "127.0.0.1", port)
            .unwrap_err();
        assert!(e.to_string().contains("Could not reach 127.0.0.1"), "{e}");
    }

    #[test]
    fn a_silent_controller_is_reported_as_lost() {
        // Accepts the TCP connection and answers the first status request, then goes quiet.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut chunk = [0u8; 64];
            let _ = s.read(&mut chunk);
            let _ = s.write_all(b"<Idle|MPos:0.000,0.000,0.000|FS:0,0>\r\n");
            thread::sleep(Duration::from_secs(30));
        });
        let mut link = NetLink::connect(NetProtocol::Telnet, "127.0.0.1", port).unwrap();
        link.send(b"?").unwrap();
        let start = Instant::now();
        let mut got_status = false;
        let outcome = loop {
            match link.read_line() {
                Ok(Some(l)) => got_status |= l.starts_with("<Idle"),
                Ok(None) => {}
                Err(e) => break e,
            }
            assert!(start.elapsed() < Duration::from_secs(25), "never gave up");
        };
        assert!(got_status);
        assert!(
            outcome.to_string().contains("stopped answering"),
            "{outcome}"
        );
        assert!(!link.is_open(), "a lost link must report closed");
        assert!(start.elapsed() >= PROBE_AFTER + LOST_AFTER - Duration::from_secs(1));
    }

    #[test]
    fn the_discovery_wire_names_match_the_connection_kind_names() {
        // The discovery report goes straight into the front end's ConnectionSettings, whose
        // ConnectionKind accepts exactly "websocket" and "telnet". Serde's snake_case would
        // otherwise turn WebSocket into "web_socket" and the UI would treat it as Telnet.
        assert_eq!(
            serde_json::to_string(&NetProtocol::WebSocket).unwrap(),
            "\"websocket\""
        );
        assert_eq!(
            serde_json::to_string(&NetProtocol::Telnet).unwrap(),
            "\"telnet\""
        );
    }
}
