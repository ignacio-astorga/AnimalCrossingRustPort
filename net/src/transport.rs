//! Length-framed, nonblocking TCP restricted to localhost for the prototype.

use crate::protocol::{MAX_PLAYERS, NetMessage};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    time::{Duration, Instant},
};

pub const MAX_FRAME_BYTES: usize = 4096;
const MAX_QUEUED: usize = 8;
const FRAMES_PER_POLL: usize = 4;
const FRAME_TIMEOUT: Duration = Duration::from_secs(3);
const PEER_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeerId(pub u64);

#[derive(Debug)]
pub enum TransportEvent {
    Connected(PeerId),
    Message(PeerId, NetMessage),
    Disconnected(PeerId),
}

pub trait Transport {
    /// Services bounded work without waiting on the socket.
    fn poll(&mut self, now: Instant) -> io::Result<Vec<TransportEvent>>;

    /// Queues a message. A full queue returns `WouldBlock`.
    fn try_send(&mut self, peer: PeerId, message: &NetMessage) -> io::Result<()>;

    fn disconnect(&mut self, peer: PeerId);
}

struct Outgoing {
    bytes: Vec<u8>,
    written: usize,
}

struct Connection {
    id: PeerId,
    stream: TcpStream,
    announced: bool,
    last_message: Instant,
    frame_started: Option<Instant>,
    header: [u8; 2],
    header_read: usize,
    body: [u8; MAX_FRAME_BYTES],
    body_read: usize,
    outgoing: VecDeque<Outgoing>,
}

impl Connection {
    fn new(id: PeerId, stream: TcpStream, now: Instant) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        stream.set_nodelay(true)?;
        Ok(Self {
            id,
            stream,
            announced: false,
            last_message: now,
            frame_started: None,
            header: [0; 2],
            header_read: 0,
            body: [0; MAX_FRAME_BYTES],
            body_read: 0,
            outgoing: VecDeque::new(),
        })
    }

    fn read_one(&mut self, now: Instant) -> io::Result<Option<NetMessage>> {
        if self.header_read < self.header.len() {
            let Some(count) =
                read_available(&mut self.stream, &mut self.header[self.header_read..])?
            else {
                return Ok(None);
            };
            self.frame_started.get_or_insert(now);
            self.header_read += count;
            if self.header_read < self.header.len() {
                return Ok(None);
            }
        }

        let size = usize::from(u16::from_be_bytes(self.header));
        if size == 0 || size > MAX_FRAME_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let Some(count) = read_available(&mut self.stream, &mut self.body[self.body_read..size])?
        else {
            return Ok(None);
        };
        self.body_read += count;
        if self.body_read < size {
            return Ok(None);
        }

        let (message, remainder) = postcard::take_from_bytes(&self.body[..size])
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
        if !remainder.is_empty() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.header_read = 0;
        self.body_read = 0;
        self.frame_started = None;
        self.last_message = now;
        Ok(Some(message))
    }

    fn flush(&mut self) -> io::Result<()> {
        for _ in 0..FRAMES_PER_POLL {
            let Some(frame) = self.outgoing.front_mut() else {
                return Ok(());
            };
            match self.stream.write(&frame.bytes[frame.written..]) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(count) => frame.written += count,
                Err(error) if is_pending(&error) => return Ok(()),
                Err(error) => return Err(error),
            }
            if frame.written == frame.bytes.len() {
                self.outgoing.pop_front();
            }
        }
        Ok(())
    }

    fn queue(&mut self, message: &NetMessage) -> io::Result<()> {
        if self.outgoing.len() >= MAX_QUEUED {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let mut bytes = [0; MAX_FRAME_BYTES + 2];
        let size = postcard::to_slice(message, &mut bytes[2..])
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?
            .len();
        bytes[..2].copy_from_slice(&(size as u16).to_be_bytes());
        self.outgoing.push_back(Outgoing {
            bytes: bytes[..size + 2].to_vec(),
            written: 0,
        });
        Ok(())
    }

    fn timed_out(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.last_message) >= PEER_TIMEOUT
            || self
                .frame_started
                .is_some_and(|start| now.saturating_duration_since(start) >= FRAME_TIMEOUT)
    }
}

fn is_pending(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

fn read_available(stream: &mut TcpStream, out: &mut [u8]) -> io::Result<Option<usize>> {
    match stream.read(out) {
        Ok(0) => Err(io::ErrorKind::UnexpectedEof.into()),
        Ok(count) => Ok(Some(count)),
        Err(error) if is_pending(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

pub struct TcpTransport {
    listener: Option<TcpListener>,
    connections: Vec<Connection>,
    next_id: u64,
}

impl TcpTransport {
    pub fn bind(address: SocketAddr) -> io::Result<Self> {
        require_loopback(address)?;
        let listener = TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener: Some(listener),
            connections: Vec::with_capacity(MAX_PLAYERS),
            next_id: 1,
        })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener
            .as_ref()
            .ok_or(io::ErrorKind::NotConnected)?
            .local_addr()
    }

    pub fn connect(address: SocketAddr, timeout: Duration) -> io::Result<(Self, PeerId)> {
        require_loopback(address)?;
        let stream = TcpStream::connect_timeout(&address, timeout)?;
        let peer = PeerId(1);
        Ok((
            Self {
                listener: None,
                connections: vec![Connection::new(peer, stream, Instant::now())?],
                next_id: 2,
            },
            peer,
        ))
    }
}

fn require_loopback(address: SocketAddr) -> io::Result<()> {
    if address.ip().is_loopback() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the multiplayer prototype accepts only loopback addresses",
        ))
    }
}

impl Transport for TcpTransport {
    fn poll(&mut self, now: Instant) -> io::Result<Vec<TransportEvent>> {
        if let Some(listener) = &self.listener {
            for _ in 0..MAX_PLAYERS {
                let (stream, _) = match listener.accept() {
                    Ok(connection) => connection,
                    Err(error) if is_pending(&error) => break,
                    Err(error) => return Err(error),
                };
                if self.connections.len() < MAX_PLAYERS {
                    let id = PeerId(self.next_id);
                    if let Ok(connection) = Connection::new(id, stream, now) {
                        self.next_id += 1;
                        self.connections.push(connection);
                    }
                }
            }
        }

        let mut events = Vec::new();
        self.connections.retain_mut(|connection| {
            let id = connection.id;
            if !connection.announced {
                connection.announced = true;
                events.push(TransportEvent::Connected(id));
            }
            let mut keep = !connection.timed_out(now) && connection.flush().is_ok();
            if keep {
                for _ in 0..FRAMES_PER_POLL {
                    match connection.read_one(now) {
                        Ok(Some(message)) => events.push(TransportEvent::Message(id, message)),
                        Ok(None) => break,
                        Err(_) => {
                            keep = false;
                            break;
                        }
                    }
                }
            }
            if !keep {
                events.push(TransportEvent::Disconnected(id));
            }
            keep
        });
        Ok(events)
    }

    fn try_send(&mut self, peer: PeerId, message: &NetMessage) -> io::Result<()> {
        self.connections
            .iter_mut()
            .find(|connection| connection.id == peer)
            .ok_or(io::ErrorKind::NotConnected)?
            .queue(message)
    }

    fn disconnect(&mut self, peer: PeerId) {
        self.connections.retain(|connection| connection.id != peer);
    }
}
