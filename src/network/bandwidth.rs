use std::time::Instant;

/// Congestion state reported by [`NetworkBandwidthMonitor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BandwidthState {
    #[default]
    Normal,
    Warning,
    Critical,
}

#[derive(Debug, Clone)]
pub struct NetworkBandwidthSnapshot {
    pub current_usage_mbps: f64,
    pub total_link_capacity_mbps: f64,
    pub free_bandwidth_mbps: f64,
    pub usage_percentage: f64,
    pub state: BandwidthState,
    pub interface_name: String,
    pub vban_audio_mbps: f64,
}

impl Default for NetworkBandwidthSnapshot {
    fn default() -> Self {
        Self {
            current_usage_mbps: 0.0,
            total_link_capacity_mbps: 100.0,
            free_bandwidth_mbps: 100.0,
            usage_percentage: 0.0,
            state: BandwidthState::Normal,
            interface_name: "Local Network".to_string(),
            vban_audio_mbps: 0.0,
        }
    }
}

impl NetworkBandwidthSnapshot {
    pub fn usage_text(&self) -> String {
        format!(
            "using {:.1} of {:.0} Mbps",
            self.current_usage_mbps, self.total_link_capacity_mbps
        )
    }

    pub fn free_text(&self) -> String {
        format!("({:.1} Mbps free)", self.free_bandwidth_mbps)
    }

    pub fn status_icon(&self) -> &'static str {
        match self.state {
            BandwidthState::Critical => "!",
            BandwidthState::Warning => "!",
            BandwidthState::Normal => "•",
        }
    }
}

/// Evaluates bandwidth congestion thresholds matching `NetworkBandwidthMonitor`.
pub fn classify_bandwidth_state(usage_percentage: f64, free_mbps: f64) -> BandwidthState {
    if usage_percentage >= 85.0 || free_mbps < 5.0 {
        BandwidthState::Critical
    } else if usage_percentage >= 70.0 || free_mbps < 15.0 {
        BandwidthState::Warning
    } else {
        BandwidthState::Normal
    }
}

/// Monitors active network interface byte deltas to estimate link usage and headroom.
pub struct NetworkBandwidthMonitor {
    last_bytes: Option<u64>,
    last_measurement_time: Option<Instant>,
    last_monitored_ip: Option<String>,
}

impl Default for NetworkBandwidthMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl NetworkBandwidthMonitor {
    pub fn new() -> Self {
        Self {
            last_bytes: None,
            last_measurement_time: None,
            last_monitored_ip: None,
        }
    }

    /// Computes a snapshot from caller-supplied interface counters (useful for testing and cross-platform reuse).
    pub fn update_from_counters(
        &mut self,
        interface_name: impl Into<String>,
        current_bytes: u64,
        capacity_mbps_raw: f64,
        vban_bitrate_kbps: f64,
        now: Instant,
    ) -> NetworkBandwidthSnapshot {
        let mut current_usage_mbps = 0.0;
        if let (Some(prev_bytes), Some(prev_time)) = (self.last_bytes, self.last_measurement_time) {
            let seconds = now.saturating_duration_since(prev_time).as_secs_f64();
            if seconds > 0.2 {
                let delta = current_bytes.saturating_sub(prev_bytes);
                current_usage_mbps = (delta as f64 * 8.0) / (seconds * 1_000_000.0);
            }
        }

        self.last_bytes = Some(current_bytes);
        self.last_measurement_time = Some(now);

        let capacity_mbps = if capacity_mbps_raw >= 10.0 {
            capacity_mbps_raw
        } else {
            100.0
        };
        let free_mbps = (capacity_mbps - current_usage_mbps).max(0.0);
        let percentage = if capacity_mbps > 0.0 {
            (current_usage_mbps / capacity_mbps) * 100.0
        } else {
            0.0
        };

        let state = classify_bandwidth_state(percentage, free_mbps);

        NetworkBandwidthSnapshot {
            current_usage_mbps: (current_usage_mbps * 10.0).round() / 10.0,
            total_link_capacity_mbps: capacity_mbps.round(),
            free_bandwidth_mbps: (free_mbps * 10.0).round() / 10.0,
            usage_percentage: (percentage * 10.0).round() / 10.0,
            state,
            interface_name: interface_name.into(),
            vban_audio_mbps: ((vban_bitrate_kbps / 1000.0) * 100.0).round() / 100.0,
        }
    }

    /// Queries the OS for the active interface matching `local_ip` (or best physical adapter)
    /// and returns an updated bandwidth snapshot.
    pub fn update(&mut self, local_ip: Option<&str>, vban_bitrate_kbps: f64) -> NetworkBandwidthSnapshot {
        if self.last_monitored_ip.as_deref() != local_ip {
            self.last_bytes = None;
            self.last_measurement_time = None;
            self.last_monitored_ip = local_ip.map(ToOwned::to_owned);
        }

        if let Some((name, total_bytes, capacity_mbps)) = query_active_interface_stats(local_ip) {
            self.update_from_counters(name, total_bytes, capacity_mbps, vban_bitrate_kbps, Instant::now())
        } else {
            NetworkBandwidthSnapshot {
                vban_audio_mbps: ((vban_bitrate_kbps / 1000.0) * 100.0).round() / 100.0,
                ..NetworkBandwidthSnapshot::default()
            }
        }
    }
}

#[cfg(windows)]
fn query_active_interface_stats(local_ip: Option<&str>) -> Option<(String, u64, f64)> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::NO_ERROR;
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GetIfEntry, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
        GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH, MIB_IFROW,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    const IF_TYPE_ETHERNET_CSMACD: u32 = 6;
    const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
    const IF_TYPE_IEEE80211: u32 = 71;

    let mut out_len: u32 = 16 * 1024;
    let mut buf = vec![0u8; out_len as usize];
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;

    // SAFETY: Buffer sized to `out_len`.
    let ret = unsafe {
        GetAdaptersAddresses(
            AF_INET as u32,
            flags,
            null_mut(),
            buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
            &mut out_len,
        )
    };
    if ret != NO_ERROR {
        return None;
    }

    let target_ip = local_ip.filter(|ip| !ip.trim().is_empty() && !ip.trim().starts_with("127."));
    let mut best: Option<(i32, u32, String, f64)> = None;

    let mut curr = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !curr.is_null() {
        // SAFETY: Valid node inside OS-populated buffer.
        let adapter = unsafe { &*curr };
        curr = adapter.Next;

        if adapter.OperStatus != IfOperStatusUp || adapter.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
            continue;
        }

        let mut matched_ip = false;
        let mut uc = adapter.FirstUnicastAddress;
        while !uc.is_null() {
            let uc_ref = unsafe { &*uc };
            uc = uc_ref.Next;
            let sa = uc_ref.Address.lpSockaddr;
            if !sa.is_null() && unsafe { (*sa).sa_family } == AF_INET {
                let sin = unsafe { &*(sa as *const SOCKADDR_IN) };
                let b = unsafe { sin.sin_addr.S_un.S_un_b };
                let ip_str = format!("{}.{}.{}.{}", b.s_b1, b.s_b2, b.s_b3, b.s_b4);
                if let Some(t) = target_ip {
                    if ip_str.eq_ignore_ascii_case(t) {
                        matched_ip = true;
                        break;
                    }
                }
            }
        }

        let priority = if matched_ip {
            100
        } else if adapter.IfType == IF_TYPE_ETHERNET_CSMACD {
            2
        } else if adapter.IfType == IF_TYPE_IEEE80211 {
            1
        } else {
            0
        };

        if best.as_ref().is_none_or(|b| priority > b.0) {
            let if_index = unsafe { adapter.Anonymous1.Anonymous.IfIndex };
            let name = wide_to_string(adapter.FriendlyName);
            let speed_bps = adapter.TransmitLinkSpeed.max(adapter.ReceiveLinkSpeed);
            let cap_mbps = if speed_bps > 0 && speed_bps < u64::MAX {
                speed_bps as f64 / 1_000_000.0
            } else {
                100.0
            };
            best = Some((priority, if_index, name, cap_mbps));
        }
    }

    let (_, if_index, name, cap_mbps) = best?;
    let mut row: MIB_IFROW = unsafe { std::mem::zeroed() };
    row.dwIndex = if_index;
    // SAFETY: Valid zeroed MIB_IFROW with dwIndex initialized.
    if unsafe { GetIfEntry(&mut row) } != NO_ERROR {
        return None;
    }

    let total_bytes = row.dwInOctets as u64 + row.dwOutOctets as u64;
    Some((name, total_bytes, cap_mbps))
}

#[cfg(not(windows))]
fn query_active_interface_stats(_local_ip: Option<&str>) -> Option<(String, u64, f64)> {
    None
}

#[cfg(windows)]
fn wide_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    unsafe {
        while *ptr.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    }
}
