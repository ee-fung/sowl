use std::fs;
use std::io;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use netlink_packet_core::constants::{NLM_F_DUMP, NLM_F_REQUEST};
use netlink_packet_core::{NetlinkHeader, NetlinkMessage, NetlinkPayload};
use netlink_packet_route::route::{RouteAttribute, RouteMessage};
use netlink_packet_route::rule::{RuleAttribute, RuleMessage};
use netlink_packet_route::{AddressFamily, RouteNetlinkMessage};
use netlink_sys::constants::NETLINK_ROUTE;
use netlink_sys::{Socket, SocketAddr};
use sowl_core::net::{
    RouteInfo, RuleInfo, select_default_iface_in_table, select_fwmark_default_table,
};

const RECV_BUF_LEN: usize = 65536;
static SEQ_COUNTER: AtomicU32 = AtomicU32::new(1000);

fn dump(sock: &Socket, inner: RouteNetlinkMessage) -> Option<Vec<RouteNetlinkMessage>> {
    let sequence = SEQ_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut header = NetlinkHeader::default();
    header.flags = NLM_F_REQUEST | NLM_F_DUMP;
    header.sequence_number = sequence;
    let mut msg = NetlinkMessage::new(header, NetlinkPayload::InnerMessage(inner));
    msg.finalize();
    let mut bytes = vec![0u8; msg.buffer_len()];
    msg.serialize(&mut bytes);
    sock.send(&bytes, 0).ok()?;

    let mut out = Vec::new();
    let mut buf: Vec<u8> = Vec::with_capacity(RECV_BUF_LEN);
    let deadline = Instant::now() + Duration::from_millis(800);
    while Instant::now() < deadline {
        match sock.recv(&mut buf, 0) {
            Ok(n) => {
                let n = n.min(buf.len());
                if n < 16 {
                    return None;
                }
                let mut offset = 0usize;
                while offset + 16 <= n {
                    let len = u32::from_ne_bytes([
                        buf[offset],
                        buf[offset + 1],
                        buf[offset + 2],
                        buf[offset + 3],
                    ]) as usize;
                    if len < 16 || offset + len > n {
                        return None;
                    }
                    if let Ok(parsed) = NetlinkMessage::<RouteNetlinkMessage>::deserialize(
                        &buf[offset..offset + len],
                    ) && parsed.header.sequence_number == sequence
                    {
                        match &parsed.payload {
                            NetlinkPayload::Done(_) => return Some(out),
                            NetlinkPayload::Error(_) => return None,
                            NetlinkPayload::InnerMessage(inner_msg) => out.push(inner_msg.clone()),
                            _ => {}
                        }
                    }
                    offset += (len + 3) & !3;
                }
                buf.clear();
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => return None,
        }
    }
    Some(out)
}

fn query_rules(sock: &Socket) -> Option<Vec<RuleInfo>> {
    let mut msg = RuleMessage::default();
    msg.header.family = AddressFamily::Inet;
    let msgs = dump(sock, RouteNetlinkMessage::GetRule(msg))?;
    let mut rules = Vec::new();
    for m in msgs {
        if let RouteNetlinkMessage::NewRule(rm) | RouteNetlinkMessage::GetRule(rm) = m {
            let mut fwmark = None;
            let mut fwmask = None;
            let mut table_attr = None;
            for attr in &rm.attributes {
                match attr {
                    RuleAttribute::FwMark(v) => fwmark = Some(*v),
                    RuleAttribute::FwMask(v) => fwmask = Some(*v),
                    RuleAttribute::Table(t) => table_attr = Some(*t),
                    _ => {}
                }
            }
            rules.push(RuleInfo {
                is_inet4: !matches!(rm.header.family, AddressFamily::Inet6),
                fwmark,
                fwmask,
                table: table_attr.unwrap_or(rm.header.table as u32),
            });
        }
    }
    Some(rules)
}

fn query_routes(sock: &Socket) -> Option<Vec<RouteInfo>> {
    let mut msg = RouteMessage::default();
    msg.header.address_family = AddressFamily::Inet;
    let msgs = dump(sock, RouteNetlinkMessage::GetRoute(msg))?;
    let mut routes = Vec::new();
    for m in msgs {
        if let RouteNetlinkMessage::NewRoute(rm) | RouteNetlinkMessage::GetRoute(rm) = m {
            let mut oif = None;
            let mut table_attr = None;
            for attr in &rm.attributes {
                match attr {
                    RouteAttribute::Oif(idx) => oif = Some(*idx),
                    RouteAttribute::Table(t) => table_attr = Some(*t),
                    _ => {}
                }
            }
            routes.push(RouteInfo {
                is_inet4: !matches!(rm.header.address_family, AddressFamily::Inet6),
                prefix_len: rm.header.destination_prefix_length,
                table: table_attr.unwrap_or(rm.header.table as u32),
                oif,
            });
        }
    }
    Some(routes)
}

fn ifindex_to_name(ifindex: u32) -> Option<String> {
    let rd = fs::read_dir("/sys/class/net").ok()?;
    for entry in rd.flatten() {
        let path = entry.path().join("ifindex");
        if let Ok(text) = fs::read_to_string(path)
            && text.trim().parse::<u32>().ok() == Some(ifindex)
        {
            return entry.file_name().into_string().ok();
        }
    }
    None
}

pub fn default_interface_name() -> Option<String> {
    let mut sock = Socket::new(NETLINK_ROUTE).ok()?;
    sock.bind_auto().ok()?;
    sock.connect(&SocketAddr::new(0, 0)).ok()?;
    sock.set_non_blocking(true).ok()?;
    let rules = query_rules(&sock)?;
    let table = select_fwmark_default_table(&rules)?;
    let routes = query_routes(&sock)?;
    let oif = select_default_iface_in_table(&routes, table)?;
    ifindex_to_name(oif)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn netlink_dump_parses_kernel_reply_without_hanging() {
        let mut sock = Socket::new(NETLINK_ROUTE).expect("open netlink socket");
        sock.bind_auto().expect("bind netlink");
        sock.connect(&SocketAddr::new(0, 0))
            .expect("connect kernel");
        sock.set_non_blocking(true).expect("nonblocking");
        let rules = query_rules(&sock).expect("rules dump returns");
        assert!(!rules.is_empty(), "host has routing rules");
        let _ = default_interface_name();
    }
}
