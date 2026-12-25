//! Where other devices at home find this PC.

use std::net::Ipv4Addr;
use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
    GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR, SOCKADDR_IN};

/// Ethernet and Wi-Fi, by the numbers of the IANA.
const CABLE: u32 = 6;
const RADIO: u32 = 71;

/// This PC's addresses in the home network, the one that Windows prefers first.
/// Networks without a way out are not among them: virtual machines and the like
/// make those, and no phone is in there.
pub fn home_addresses() -> Vec<Ipv4Addr> {
    let mut bytes = 16 * 1024u32;
    let mut memory: Vec<u64> = Vec::new();
    // The list can grow between the calls.
    for _ in 0..4 {
        memory.resize((bytes as usize).div_ceil(8), 0);
        // SAFETY: `memory` has room for `bytes`, and is aligned for the list.
        let error = unsafe {
            GetAdaptersAddresses(
                u32::from(AF_INET),
                GAA_FLAG_INCLUDE_GATEWAYS
                    | GAA_FLAG_SKIP_ANYCAST
                    | GAA_FLAG_SKIP_MULTICAST
                    | GAA_FLAG_SKIP_DNS_SERVER,
                std::ptr::null(),
                memory.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        match error {
            NO_ERROR => return read(memory.as_ptr().cast()),
            ERROR_BUFFER_OVERFLOW => {}
            _ => break,
        }
    }
    Vec::new()
}

fn read(mut next: *const IP_ADAPTER_ADDRESSES_LH) -> Vec<Ipv4Addr> {
    let mut found = Vec::new();
    // SAFETY: Windows made the list, and the memory that it is in outlives this
    // call. Null ends each of its chains.
    unsafe {
        while let Some(adapter) = next.as_ref() {
            next = adapter.Next;
            let real = matches!(adapter.IfType, CABLE | RADIO);
            let up = adapter.OperStatus == IfOperStatusUp;
            if !real || !up || adapter.FirstGatewayAddress.is_null() {
                continue;
            }
            let mut unicast = adapter.FirstUnicastAddress;
            while let Some(address) = unicast.as_ref() {
                unicast = address.Next;
                if let Some(ip) = ipv4(address.Address.lpSockaddr) {
                    found.push((adapter.Ipv4Metric, ip));
                }
            }
        }
    }
    found.sort();
    found.into_iter().map(|(_, ip)| ip).collect()
}

/// # Safety
/// `address` is null or one that Windows filled in.
unsafe fn ipv4(address: *const SOCKADDR) -> Option<Ipv4Addr> {
    // SAFETY: promised above. An address of this family has this layout.
    unsafe {
        if address.as_ref()?.sa_family != AF_INET {
            return None;
        }
        let bytes = (*address.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr;
        Some(Ipv4Addr::from(bytes.to_ne_bytes()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_addresses_are_real_ones() {
        for ip in home_addresses() {
            assert!(!ip.is_loopback() && !ip.is_unspecified(), "{ip}");
        }
    }
}
