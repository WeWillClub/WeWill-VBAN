use std::net::Ipv4Addr;

pub const BINDING_MODE_AUTO_LAN: &str = "AutoLAN";
pub const BINDING_MODE_DEFAULT: &str = "Default";

/// VPN / virtual adapter keywords penalized by `-100` in `AutoLAN` scoring.
const VIRTUAL_KEYWORDS: &[&str] = &[
    "vpn",
    "windscribe",
    "tap",
    "tun",
    "tailscale",
    "virtual",
    "vethernet",
    "hyper-v",
    "vmware",
    "virtualbox",
    "pdanet",
    "hotspot",
    "ezconnect",
    "wireguard",
    "zerotier",
    "tunnel",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkAdapterItem {
    pub display_name: String,
    pub binding_value: String,
    pub ip_address: String,
    pub interface_name: String,
    pub interface_type: String,
    pub is_physical: bool,
    pub has_gateway: bool,
    pub link_speed_mbps: u64,
}

/// Computes the `AutoLAN` selection score matching `WeWillVBAN.Network.NetworkHelper`.
pub fn score_interface(
    name: &str,
    description: &str,
    is_ethernet: bool,
    is_wifi: bool,
    has_gateway: bool,
) -> i32 {
    let mut score = 0;
    if is_ethernet {
        score += 50;
    }
    if is_wifi {
        score += 40;
    }
    let desc = format!("{name} {description}").to_ascii_lowercase();
    if is_virtual_name(&desc) {
        score -= 100;
    }
    if has_gateway {
        score += 30;
    }
    score
}

/// Returns `true` if `combined_lowercase` contains any VPN/virtual adapter keyword.
pub fn is_virtual_name(combined_lowercase: &str) -> bool {
    VIRTUAL_KEYWORDS.iter().any(|kw| combined_lowercase.contains(kw))
}

/// Returns `true` if the IPv4 address is eligible for LAN binding (not `127.*` or `169.254.*`).
#[inline]
pub fn is_routable_lan_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    octets[0] != 127 && !(octets[0] == 169 && octets[1] == 254)
}

/// Resolves the local IPv4 address to bind to based on user `binding_mode` and optional `target_ip`.
/// Returns `None` when the UDP socket should remain unbound (loopback target or `"Default"` mode).
pub fn resolve_bind_ip(binding_mode: &str, target_ip: Option<&str>) -> Option<String> {
    if let Some(target) = target_ip {
        if target.trim().starts_with("127.") {
            return None;
        }
    }

    if binding_mode.eq_ignore_ascii_case(BINDING_MODE_DEFAULT) {
        return None;
    }

    let trimmed = binding_mode.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(BINDING_MODE_AUTO_LAN) {
        return get_best_physical_lan_ip();
    }

    if let Ok(ip) = trimmed.parse::<Ipv4Addr>() {
        return Some(ip.to_string());
    }

    get_best_physical_lan_ip()
}

/// Enumerates outbound adapter choices for settings UI (`AutoLAN`, `Default`, plus active IPv4 NICs).
pub fn get_available_adapters() -> Vec<NetworkAdapterItem> {
    let mut list = vec![
        NetworkAdapterItem {
            display_name: "Auto (Physical LAN / Bypass VPN) [Recommended]".to_string(),
            binding_value: BINDING_MODE_AUTO_LAN.to_string(),
            ip_address: String::new(),
            interface_name: String::new(),
            interface_type: String::new(),
            is_physical: true,
            has_gateway: false,
            link_speed_mbps: 0,
        },
        NetworkAdapterItem {
            display_name: "Windows Default (System Routing)".to_string(),
            binding_value: BINDING_MODE_DEFAULT.to_string(),
            ip_address: String::new(),
            interface_name: String::new(),
            interface_type: String::new(),
            is_physical: false,
            has_gateway: false,
            link_speed_mbps: 0,
        },
    ];

    list.extend(enumerate_active_ipv4_adapters());
    list
}

/// Finds the highest-scoring active physical LAN IPv4 address using `AutoLAN` scoring.
pub fn get_best_physical_lan_ip() -> Option<String> {
    let mut adapters = enumerate_active_ipv4_adapters();
    adapters.sort_by_key(|a| {
        let is_eth = a.interface_type == "Ethernet";
        let is_wifi = a.interface_type == "Wi-Fi";
        let score = score_interface(&a.interface_name, &a.display_name, is_eth, is_wifi, a.has_gateway);
        -score
    });
    adapters.into_iter().map(|a| a.ip_address).next()
}

/// Queries active non-loopback IPv4 adapters with their friendly names, types, gateways, and link speeds.
#[cfg(windows)]
pub fn enumerate_active_ipv4_adapters() -> Vec<NetworkAdapterItem> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    const IF_TYPE_ETHERNET_CSMACD: u32 = 6;
    const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
    const IF_TYPE_IEEE80211: u32 = 71;

    let mut out_len: u32 = 16 * 1024;
    let mut buf: Vec<u8> = vec![0u8; out_len as usize];
    let flags = GAA_FLAG_INCLUDE_GATEWAYS;

    // SAFETY: GetAdaptersAddresses writes IP_ADAPTER_ADDRESSES_LH structs into `buf` bounded by `out_len`.
    let mut ret = unsafe {
        GetAdaptersAddresses(
            AF_INET as u32,
            flags,
            null_mut(),
            buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
            &mut out_len,
        )
    };
    if ret == ERROR_BUFFER_OVERFLOW {
        buf.resize(out_len as usize, 0);
        // SAFETY: `buf` has been resized to the exact byte length requested by Windows.
        ret = unsafe {
            GetAdaptersAddresses(
                AF_INET as u32,
                flags,
                null_mut(),
                buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
                &mut out_len,
            )
        };
    }

    if ret != NO_ERROR {
        return Vec::new();
    }

    let mut result = Vec::new();
    let mut curr = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;

    while !curr.is_null() {
        // SAFETY: `curr` points into the OS-populated buffer within `buf`.
        let adapter = unsafe { &*curr };
        curr = adapter.Next;

        if adapter.OperStatus != IfOperStatusUp || adapter.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
            continue;
        }

        let name = wide_ptr_to_string(adapter.FriendlyName);
        let desc = wide_ptr_to_string(adapter.Description);
        let combined = format!("{name} {desc}").to_ascii_lowercase();
        let is_virtual = is_virtual_name(&combined);
        let type_label = if adapter.IfType == IF_TYPE_ETHERNET_CSMACD {
            "Ethernet"
        } else if adapter.IfType == IF_TYPE_IEEE80211 {
            "Wi-Fi"
        } else {
            "Virtual/Other"
        };

        let mut has_gateway = false;
        let mut gw = adapter.FirstGatewayAddress;
        while !gw.is_null() {
            // SAFETY: Valid gateway node in OS buffer.
            let gw_ref = unsafe { &*gw };
            gw = gw_ref.Next;
            let sa = gw_ref.Address.lpSockaddr;
            if !sa.is_null() {
                // SAFETY: Valid SOCKADDR pointer.
                let family = unsafe { (*sa).sa_family };
                if family == AF_INET {
                    let sin = unsafe { &*(sa as *const SOCKADDR_IN) };
                    let bytes = unsafe { sin.sin_addr.S_un.S_un_b };
                    let ip = Ipv4Addr::new(bytes.s_b1, bytes.s_b2, bytes.s_b3, bytes.s_b4);
                    if !ip.is_unspecified() {
                        has_gateway = true;
                        break;
                    }
                }
            }
        }

        let link_speed_bps = adapter.TransmitLinkSpeed.max(adapter.ReceiveLinkSpeed);
        let link_speed_mbps = if link_speed_bps > 0 && link_speed_bps < u64::MAX {
            link_speed_bps / 1_000_000
        } else {
            0
        };

        let mut unicast = adapter.FirstUnicastAddress;
        while !unicast.is_null() {
            // SAFETY: Valid unicast node in OS buffer.
            let uc_ref = unsafe { &*unicast };
            unicast = uc_ref.Next;
            let sa = uc_ref.Address.lpSockaddr;
            if sa.is_null() {
                continue;
            }
            // SAFETY: Valid SOCKADDR pointer.
            let family = unsafe { (*sa).sa_family };
            if family != AF_INET {
                continue;
            }
            let sin = unsafe { &*(sa as *const SOCKADDR_IN) };
            let bytes = unsafe { sin.sin_addr.S_un.S_un_b };
            let ip = Ipv4Addr::new(bytes.s_b1, bytes.s_b2, bytes.s_b3, bytes.s_b4);
            if !is_routable_lan_ipv4(ip) {
                continue;
            }

            let ip_str = ip.to_string();
            let mut friendly = format!("[{type_label}] {name} ({ip_str})");
            if is_virtual {
                friendly.push_str(" [VPN/Virtual]");
            }

            result.push(NetworkAdapterItem {
                display_name: friendly,
                binding_value: ip_str.clone(),
                ip_address: ip_str,
                interface_name: name.clone(),
                interface_type: type_label.to_string(),
                is_physical: !is_virtual,
                has_gateway,
                link_speed_mbps,
            });
        }
    }

    result
}

#[cfg(not(windows))]
pub fn enumerate_active_ipv4_adapters() -> Vec<NetworkAdapterItem> {
    Vec::new()
}

#[cfg(windows)]
fn wide_ptr_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    // SAFETY: Windows API guarantees null-terminated UTF-16 strings.
    unsafe {
        while *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        String::from_utf16_lossy(slice)
    }
}
