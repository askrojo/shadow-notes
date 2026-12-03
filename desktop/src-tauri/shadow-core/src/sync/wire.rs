//! The encrypted connection between two devices.
//!
//! Every connection is a Noise handshake over TCP, so only paired devices can
//! talk and nothing on the network can read or change what they send. Devices
//! already paired use `XX` and check the other side's key against the paired
//! list. Pairing uses `XXpsk3` with a key made from the code shown on the other
//! device, so only someone who can see that code (or scan its QR code) can pair.

use serde::{de::DeserializeOwned, Serialize};
use snow::{HandshakeState, TransportState};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

pub const SYNC_PATTERN: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
pub const PAIR_PATTERN: &str = "Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s";
/// First byte a connection starts with: a sync between paired devices, or pairing.
pub const KIND_SYNC: u8 = b'S';
pub const KIND_PAIR: u8 = b'P';
/// Bumped when the protocol changes in a way older versions can't follow (2: renames,
/// tombstones and conflict counts, shadow notes 1.3).
pub const VERSION: u8 = 2;

const NOISE_MAX: usize = 65535;
/// Plain text per Noise message (the rest is the 16-byte tag).
const CHUNK: usize = NOISE_MAX - 16;
/// The biggest single thing sent: an attachment at the size limit, with room to spare.
pub const MAX_MESSAGE: usize = 260 * 1024 * 1024;

pub type Result<T> = std::result::Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

pub struct Channel {
    stream: TcpStream,
    noise: TransportState,
    /// The other device's public key, as checked during the handshake.
    pub remote_key: Vec<u8>,
}

fn psk_of(code: &str) -> [u8; 32] {
    use blake2::{Blake2s256, Digest};
    let mut h = Blake2s256::new();
    h.update(b"shadow notes pairing v1\0");
    h.update(normalize_code(code).as_bytes());
    h.finalize().into()
}

/// The code as typed: spaces, dashes and case don't matter, and the letters that
/// look like digits are read as those digits.
pub fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        })
        .collect()
}

fn builder<'a>(pattern: &str, key: &'a [u8], psk: Option<&'a [u8; 32]>) -> Result<snow::Builder<'a>> {
    let mut b = snow::Builder::new(pattern.parse().map_err(err)?).local_private_key(key).map_err(err)?;
    if let Some(psk) = psk {
        b = b.psk(3, psk).map_err(err)?;
    }
    b.prologue(b"shadow-notes-sync").map_err(err)
}

fn write_frame(stream: &mut TcpStream, data: &[u8]) -> Result<()> {
    let len = u16::try_from(data.len()).map_err(|_| "message too long".to_string())?;
    stream.write_all(&len.to_be_bytes()).map_err(err)?;
    stream.write_all(data).map_err(err)
}

fn read_frame(stream: &mut TcpStream, buf: &mut Vec<u8>) -> Result<()> {
    let mut len = [0u8; 2];
    stream.read_exact(&mut len).map_err(err)?;
    buf.resize(u16::from_be_bytes(len) as usize, 0);
    stream.read_exact(buf).map_err(err)
}

/// Runs the three handshake messages. The initiator writes first.
fn handshake(stream: &mut TcpStream, mut hs: HandshakeState, initiator: bool) -> Result<(TransportState, Vec<u8>)> {
    let mut msg = vec![0u8; NOISE_MAX];
    let mut payload = vec![0u8; NOISE_MAX];
    let mut buf = Vec::new();
    let mut writing = initiator;
    while !hs.is_handshake_finished() {
        if writing {
            let n = hs.write_message(&[], &mut msg).map_err(err)?;
            write_frame(stream, &msg[..n])?;
        } else {
            read_frame(stream, &mut buf)?;
            hs.read_message(&buf, &mut payload).map_err(|_| "the other device could not be verified".to_string())?;
        }
        writing = !writing;
    }
    let remote = hs.get_remote_static().ok_or("no key from the other device")?.to_vec();
    Ok((hs.into_transport_mode().map_err(err)?, remote))
}

fn prepare(stream: &TcpStream) -> Result<()> {
    stream.set_nodelay(true).map_err(err)?;
    stream.set_read_timeout(Some(Duration::from_secs(30))).map_err(err)?;
    stream.set_write_timeout(Some(Duration::from_secs(30))).map_err(err)
}

impl Channel {
    /// Opens a connection to a device: `pair` holds the pairing code when pairing.
    pub fn connect(mut stream: TcpStream, key: &[u8], pair: Option<&str>) -> Result<Self> {
        prepare(&stream)?;
        let psk = pair.map(psk_of);
        let (kind, pattern) = if pair.is_some() { (KIND_PAIR, PAIR_PATTERN) } else { (KIND_SYNC, SYNC_PATTERN) };
        stream.write_all(&[kind, VERSION]).map_err(err)?;
        let hs = builder(pattern, key, psk.as_ref())?.build_initiator().map_err(err)?;
        let (noise, remote_key) = handshake(&mut stream, hs, true)?;
        Ok(Self { stream, noise, remote_key })
    }

    /// Reads which kind of connection this is, before `accept`.
    pub fn kind(stream: &mut TcpStream) -> Result<u8> {
        prepare(stream)?;
        let mut head = [0u8; 2];
        stream.read_exact(&mut head).map_err(err)?;
        if head[1] != VERSION {
            return Err("the other device runs a different version of shadow notes; update both".into());
        }
        Ok(head[0])
    }

    /// Answers a connection: `pair` holds the code this device is showing, when pairing.
    pub fn accept(mut stream: TcpStream, key: &[u8], pair: Option<&str>) -> Result<Self> {
        let psk = pair.map(psk_of);
        let pattern = if pair.is_some() { PAIR_PATTERN } else { SYNC_PATTERN };
        let hs = builder(pattern, key, psk.as_ref())?.build_responder().map_err(err)?;
        let (noise, remote_key) = handshake(&mut stream, hs, false)?;
        Ok(Self { stream, noise, remote_key })
    }

    pub fn peer_addr(&self) -> Option<std::net::SocketAddr> {
        self.stream.peer_addr().ok()
    }

    /// Sends bytes of any length: their length first, then the bytes in pieces.
    pub fn send_bytes(&mut self, data: &[u8]) -> Result<()> {
        if data.len() > MAX_MESSAGE {
            return Err("file too big to sync".into());
        }
        let mut out = vec![0u8; NOISE_MAX];
        let n = self.noise.write_message(&(data.len() as u32).to_be_bytes(), &mut out).map_err(err)?;
        write_frame(&mut self.stream, &out[..n])?;
        for chunk in data.chunks(CHUNK) {
            let n = self.noise.write_message(chunk, &mut out).map_err(err)?;
            write_frame(&mut self.stream, &out[..n])?;
        }
        self.stream.flush().map_err(err)
    }

    pub fn recv_bytes(&mut self) -> Result<Vec<u8>> {
        let mut frame = Vec::new();
        let mut plain = vec![0u8; NOISE_MAX];
        read_frame(&mut self.stream, &mut frame)?;
        let n = self.noise.read_message(&frame, &mut plain).map_err(|_| "the connection was tampered with".to_string())?;
        if n != 4 {
            return Err("unexpected message".into());
        }
        let len = u32::from_be_bytes(plain[..4].try_into().unwrap()) as usize;
        if len > MAX_MESSAGE {
            return Err("message too big".into());
        }
        let mut out = Vec::with_capacity(len);
        while out.len() < len {
            read_frame(&mut self.stream, &mut frame)?;
            let n = self.noise.read_message(&frame, &mut plain).map_err(|_| "the connection was tampered with".to_string())?;
            out.extend_from_slice(&plain[..n]);
        }
        if out.len() != len {
            return Err("message length mismatch".into());
        }
        Ok(out)
    }

    pub fn send<T: Serialize>(&mut self, msg: &T) -> Result<()> {
        self.send_bytes(&serde_json::to_vec(msg).map_err(err)?)
    }

    pub fn recv<T: DeserializeOwned>(&mut self) -> Result<T> {
        serde_json::from_slice(&self.recv_bytes()?).map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn keypair() -> snow::Keypair {
        snow::Builder::new(SYNC_PATTERN.parse().unwrap()).generate_keypair().unwrap()
    }

    #[test]
    fn talks_both_ways_and_carries_big_files() {
        let (a, b) = (keypair(), keypair());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let b_private = b.private.clone();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            assert_eq!(Channel::kind(&mut s).unwrap(), KIND_SYNC);
            let mut ch = Channel::accept(s, &b_private, None).unwrap();
            let got = ch.recv_bytes().unwrap();
            ch.send_bytes(&got).unwrap();
            ch.remote_key.clone()
        });
        let mut ch = Channel::connect(TcpStream::connect(addr).unwrap(), &a.private, None).unwrap();
        assert_eq!(ch.remote_key, b.public);
        let big: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        ch.send_bytes(&big).unwrap();
        assert_eq!(ch.recv_bytes().unwrap(), big);
        assert_eq!(server.join().unwrap(), a.public);
    }

    #[test]
    fn pairing_needs_the_right_code() {
        let (a, b) = (keypair(), keypair());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let b_private = b.private.clone();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            assert_eq!(Channel::kind(&mut s).unwrap(), KIND_PAIR);
            Channel::accept(s, &b_private, Some("K7Q4-M2XP")).and_then(|mut c| c.send_bytes(b"hello")).is_ok()
        });
        // The one who connects finds out when the answer never comes.
        let got = Channel::connect(TcpStream::connect(addr).unwrap(), &a.private, Some("K7Q4-M2XQ")).and_then(|mut c| c.recv_bytes());
        assert!(got.is_err());
        assert!(!server.join().unwrap());

        // Typed in lower case without the dash, and with O for 0: still the same code.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let b_private = b.private.clone();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            Channel::kind(&mut s).unwrap();
            Channel::accept(s, &b_private, Some("K7Q0-M2XP")).and_then(|mut c| c.send_bytes(b"hello")).is_ok()
        });
        let got = Channel::connect(TcpStream::connect(addr).unwrap(), &a.private, Some("k7qo m2xp")).and_then(|mut c| c.recv_bytes());
        assert_eq!(got.unwrap(), b"hello");
        assert!(server.join().unwrap());
    }
}
