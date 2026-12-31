use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use socket2::{Domain, Protocol, Socket, Type};

/// Default UDP send buffer size matching `WeWillVBAN.Network.VbanSender`.
pub const DEFAULT_SEND_BUFFER_SIZE: usize = 65_536;

/// Snapshot of real-time UDP sender throughput metrics.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VbanSenderMetrics {
    pub total_packets_sent: u64,
    pub total_bytes_sent: u64,
    pub packets_per_second: f64,
    pub bitrate_kbps: f64,
}

struct SenderState {
    ip_address: String,
    port: u16,
    bind_local_ip: Option<String>,
    socket: Option<UdpSocket>,
    target: Arc<RwLock<Option<SocketAddrV4>>>,
}

/// High-throughput IPv4 UDP sender for streaming VBAN packets across the LAN.
///
/// Mirrors `WeWillVBAN.Network.VbanSender`:
/// - `SO_SNDBUF = 65536`, `SO_BROADCAST = true`, blocking mode.
/// - Binds to `bind_local_ip` only when target IP does NOT start with `"127."`.
/// - Reinitializes the socket when toggling between loopback and non-loopback targets
///   or when `bind_local_ip` changes.
/// - Resolves hostnames asynchronously so callers are never blocked by DNS.
pub struct VbanSender {
    state: SenderState,
    total_packets_sent: AtomicU64,
    total_bytes_sent: AtomicU64,
    recent_packets: AtomicU64,
    recent_bytes: AtomicU64,
    last_stats_time: Instant,
    packets_per_second: f64,
    bitrate_kbps: f64,
}

impl VbanSender {
    pub fn new(ip_address: impl Into<String>, port: u16, bind_local_ip: Option<String>) -> Self {
        let ip_address = ip_address.into();
        let target = Arc::new(RwLock::new(None));
        let mut sender = Self {
            state: SenderState {
                ip_address,
                port,
                bind_local_ip,
                socket: None,
                target,
            },
            total_packets_sent: AtomicU64::new(0),
            total_bytes_sent: AtomicU64::new(0),
            recent_packets: AtomicU64::new(0),
            recent_bytes: AtomicU64::new(0),
            last_stats_time: Instant::now(),
            packets_per_second: 0.0,
            bitrate_kbps: 0.0,
        };
        sender.initialize_socket();
        sender.update_endpoint();
        sender
    }

    pub fn ip_address(&self) -> &str {
        &self.state.ip_address
    }

    pub fn port(&self) -> u16 {
        self.state.port
    }

    pub fn bind_local_ip(&self) -> Option<&str> {
        self.state.bind_local_ip.as_deref()
    }

    pub fn set_bind_local_ip(&mut self, bind_local_ip: Option<String>) {
        if self.state.bind_local_ip != bind_local_ip {
            self.state.bind_local_ip = bind_local_ip;
            self.initialize_socket();
        }
    }

    pub fn set_ip_address(&mut self, ip_address: impl Into<String>) {
        let new_ip = ip_address.into();
        if self.state.ip_address != new_ip {
            let was_loopback = is_loopback_target(&self.state.ip_address);
            let is_now_loopback = is_loopback_target(&new_ip);
            self.state.ip_address = new_ip;
            self.update_endpoint();

            if was_loopback != is_now_loopback {
                self.initialize_socket();
            }
        }
    }

    pub fn set_port(&mut self, port: u16) {
        if self.state.port != port {
            self.state.port = port;
            self.update_endpoint();
        }
    }

    pub fn total_packets_sent(&self) -> u64 {
        self.total_packets_sent.load(Ordering::Relaxed)
    }

    pub fn total_bytes_sent(&self) -> u64 {
        self.total_bytes_sent.load(Ordering::Relaxed)
    }

    pub fn packets_per_second(&self) -> f64 {
        self.packets_per_second
    }

    pub fn bitrate_kbps(&self) -> f64 {
        self.bitrate_kbps
    }

    pub fn metrics(&self) -> VbanSenderMetrics {
        VbanSenderMetrics {
            total_packets_sent: self.total_packets_sent(),
            total_bytes_sent: self.total_bytes_sent(),
            packets_per_second: self.packets_per_second,
            bitrate_kbps: self.bitrate_kbps,
        }
    }

    fn initialize_socket(&mut self) {
        let Ok(sock) = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)) else {
            self.state.socket = None;
            return;
        };

        let _ = sock.set_send_buffer_size(DEFAULT_SEND_BUFFER_SIZE);
        let _ = sock.set_broadcast(true);
        let _ = sock.set_nonblocking(false);

        let is_localhost = is_loopback_target(&self.state.ip_address);
        if !is_localhost {
            if let Some(bind_ip_str) = self.state.bind_local_ip.as_deref() {
                if let Ok(bind_ip) = bind_ip_str.trim().parse::<Ipv4Addr>() {
                    let bind_addr = SocketAddrV4::new(bind_ip, 0);
                    let _ = sock.bind(&SocketAddr::V4(bind_addr).into());
                }
            }
        }

        self.state.socket = Some(UdpSocket::from(sock));
    }

    fn update_endpoint(&mut self) {
        let ip_str = self.state.ip_address.trim();
        let port = self.state.port;

        if let Ok(ipv4) = ip_str.parse::<Ipv4Addr>() {
            if let Ok(mut guard) = self.state.target.write() {
                *guard = Some(SocketAddrV4::new(ipv4, port));
            }
            return;
        }

        if ip_str.is_empty() {
            if let Ok(mut guard) = self.state.target.write() {
                *guard = Some(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
            }
            return;
        }

        // Async background DNS resolution so we never freeze callers or UI.
        let host = ip_str.to_string();
        let target_slot = Arc::clone(&self.state.target);
        std::thread::Builder::new()
            .name("vban-dns-resolve".to_string())
            .spawn(move || {
                if let Ok(addrs) = (host.as_str(), port).to_socket_addrs() {
                    for addr in addrs {
                        if let IpAddr::V4(v4) = addr.ip() {
                            if let Ok(mut guard) = target_slot.write() {
                                *guard = Some(SocketAddrV4::new(v4, port));
                            }
                            return;
                        }
                    }
                }
            })
            .ok();
    }

    /// Sends a raw VBAN UDP packet synchronously. Transient network errors are non-fatal.
    pub fn send_packet(&self, packet: &[u8]) -> bool {
        if packet.is_empty() {
            return false;
        }
        let Some(socket) = self.state.socket.as_ref() else {
            return false;
        };
        let target = match self.state.target.read() {
            Ok(guard) => *guard,
            Err(_) => return false,
        };
        let Some(endpoint) = target else {
            return false;
        };

        match socket.send_to(packet, endpoint) {
            Ok(sent) if sent > 0 => {
                self.total_packets_sent.fetch_add(1, Ordering::Relaxed);
                self.total_bytes_sent
                    .fetch_add(sent as u64, Ordering::Relaxed);
                self.recent_packets.fetch_add(1, Ordering::Relaxed);
                self.recent_bytes.fetch_add(sent as u64, Ordering::Relaxed);
                true
            }
            _ => false,
        }
    }

    /// Updates rolling throughput metrics when at least 0.5 seconds have elapsed.
    pub fn update_metrics(&mut self) {
        let elapsed = self.last_stats_time.elapsed().as_secs_f64();
        if elapsed >= 0.5 {
            let pkts = self.recent_packets.swap(0, Ordering::Relaxed);
            let bytes = self.recent_bytes.swap(0, Ordering::Relaxed);
            self.packets_per_second = pkts as f64 / elapsed;
            self.bitrate_kbps = (bytes as f64 * 8.0 / 1000.0) / elapsed;
            self.last_stats_time = Instant::now();
        }
    }
}

#[inline]
pub fn is_loopback_target(ip: &str) -> bool {
    ip.trim().starts_with("127.")
}
