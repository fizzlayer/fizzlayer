//! Which addresses outbound requests may reach. Webhook delivery, listing an
//! upstream MCP server's tools, and shared-gateway upstreams all call a URL a
//! customer chose, so they share one filter.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// True for an address on the public internet. Loopback, private, link-local,
/// carrier-grade NAT, documentation, benchmarking, multicast and reserved
/// ranges are refused, including IPv4 written inside IPv6.
pub fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return public_v4(v4);
            }
            public_v6(v6)
        }
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || a == 0
        || (a == 100 && (64..=127).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (18..=19).contains(&b))
        || a >= 240)
}

fn public_v6(ip: Ipv6Addr) -> bool {
    let [first, second, third, fourth, ..] = ip.segments();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        || (first & 0xfe00) == 0xfc00
        || (first & 0xffc0) == 0xfe80
        || (first & 0xffc0) == 0xfec0
        // Discard-only 100::/64.
        || (first == 0x0100 && second == 0 && third == 0 && fourth == 0)
        // Teredo 2001::/32 and benchmarking 2001:2::/48 carry IPv4 inside.
        || (first == 0x2001 && second == 0)
        || (first == 0x2001 && second == 2 && third == 0)
        || (first == 0x2001 && second == 0x0db8)
        // 6to4 2002::/16 embeds any IPv4 address, private ones included.
        || first == 0x2002
        // NAT64: well-known 64:ff9b::/96 and local-use 64:ff9b:1::/48.
        || (first == 0x0064 && second == 0xff9b)
        || ip.to_ipv4().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses_pass() {
        for blocked in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "198.18.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fc00::1",
            "fd12::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "2001:db8::1",
            "64:ff9b::a00:1",
            "64:ff9b:1::a9fe:a9fe",
            "2002:7f00:1::1",
            "2001:0:4136:e378::1",
            "2001:2::1",
            "100::1",
            "192.88.99.1",
            "172.31.255.255",
        ] {
            assert!(!public_ip(blocked.parse().unwrap()), "{blocked}");
        }
        for open in [
            "1.1.1.1",
            "8.8.8.8",
            "104.18.0.1",
            "172.15.0.1",
            "172.32.0.1",
            "2606:4700::1111",
            "2001:4860:4860::8888",
            "::ffff:8.8.8.8",
        ] {
            assert!(public_ip(open.parse().unwrap()), "{open}");
        }
    }
}
