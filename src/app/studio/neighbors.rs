//! Read the OS IPv4 neighbor cache only. No shell, DNS, network probes or model
//! arguments. One device can have several addresses, and cache entries can age.
use std::{collections::BTreeMap, fmt::Write, net::Ipv4Addr};

const MAX_ROWS: usize = 128;

#[derive(Default)]
struct Snapshot {
    rows: BTreeMap<(Ipv4Addr, String), ([u8; 6], &'static str)>,
    truncated: bool,
}

impl Snapshot {
    fn add(&mut self, ip: Ipv4Addr, mac: [u8; 6], interface: String, state: &'static str) {
        if ip.octets()[0] == 0 || ip.is_loopback() || ip.octets()[0] >= 224 || mac == [0; 6] || mac[0] & 1 != 0 {
            return;
        }
        let key = (ip, interface);
        if self.rows.len() >= MAX_ROWS && !self.rows.contains_key(&key) {
            self.truncated = true;
            return;
        }
        self.rows.insert(key, (mac, state));
    }

    fn markdown(self) -> String {
        let mut text = String::from("## 局域网设备 · 本机 IPv4 邻居缓存\n\n");
        if self.rows.is_empty() {
            text.push_str("本机暂时没有可显示的邻居记录。这不代表局域网里没有其他设备。\n");
        } else {
            if self.truncated {
                let _ = writeln!(text, "记录较多，仅显示前 **{MAX_ROWS}** 条。");
            } else {
                let _ = writeln!(text, "读取到 **{}** 条有 MAC 地址的邻居记录。", self.rows.len());
            }
            text.push_str("\n| IPv4 | MAC | 接口 | 缓存状态 |\n|---|---|---|---|\n");
            for ((ip, interface), ([a, b, c, d, e, f], state)) in self.rows {
                // Interface names may contain markup. Keep the table shape fixed.
                let name: String = interface
                    .chars()
                    .take(32)
                    .map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_') { c } else { '�' })
                    .collect();
                let _ = writeln!(text, "| {ip} | {a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{f:02X} | {name} | {state} |");
            }
        }
        text.push_str("\n> 此表来自本机已有记录，可能包含上方响应地址。缓存可能过期或遗漏设备，同一设备也可能有多个地址。全网在线情况请以网关为准。");
        text
    }
}

pub(super) fn report() -> Result<String, String> {
    snapshot().map(Snapshot::markdown)
}

#[cfg(windows)]
fn snapshot() -> Result<Snapshot, String> {
    use std::ptr;
    use windows_sys::Win32::{
        Foundation::ERROR_NO_DATA,
        NetworkManagement::IpHelper::{FreeMibTable, GetIpNetTable2, MIB_IPNET_ROW2, MIB_IPNET_TABLE2},
        Networking::WinSock::{NlnsDelay, NlnsPermanent, NlnsProbe, NlnsReachable, NlnsStale, NlnsUnreachable, AF_INET},
    };

    let mut table: *mut MIB_IPNET_TABLE2 = ptr::null_mut();
    // SAFETY: IP Helper initializes the out pointer for this family on success.
    let status = unsafe { GetIpNetTable2(AF_INET, &mut table) };
    if status == ERROR_NO_DATA {
        return Ok(Snapshot::default());
    }
    if status != 0 || table.is_null() {
        return Err(format!("读取 Windows IPv4 邻居缓存失败，系统错误码 {status}。"));
    }
    let mut result = Snapshot::default();
    // SAFETY: Table is the first element of the variable-length allocation.
    // NumEntries is its length. AF_INET selects the IPv4 arm of the union.
    // Copy out only owned values before releasing the allocation.
    unsafe {
        let rows = ptr::addr_of!((*table).Table).cast::<MIB_IPNET_ROW2>();
        for index in 0..(*table).NumEntries as usize {
            let row = &*rows.add(index);
            if row.PhysicalAddressLength != 6 || row.Address.si_family != AF_INET {
                continue;
            }
            #[allow(non_upper_case_globals)]
            let state = match row.State {
                NlnsReachable => "近期可达",
                NlnsPermanent => "永久条目",
                NlnsStale => "待确认",
                NlnsDelay => "等待确认",
                NlnsProbe => "系统确认中",
                NlnsUnreachable => "不可达",
                _ => continue,
            };
            let ip = Ipv4Addr::from(row.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes());
            let mut mac = [0; 6];
            mac.copy_from_slice(&row.PhysicalAddress[..6]);
            result.add(ip, mac, row.InterfaceIndex.to_string(), state);
            if result.truncated {
                break;
            }
        }
        FreeMibTable(table.cast());
    }
    Ok(result)
}

#[cfg(target_os = "linux")]
fn snapshot() -> Result<Snapshot, String> {
    let file = std::fs::File::open("/proc/net/arp").map_err(|e| format!("无法打开本机 ARP 缓存（{e}）。"))?;
    read_arp(std::io::BufReader::new(file)).map_err(|e| format!("读取本机 ARP 缓存失败（{e}）。"))
}

#[cfg(any(target_os = "linux", test))]
fn read_arp(reader: impl std::io::BufRead) -> std::io::Result<Snapshot> {
    let mut result = Snapshot::default();
    for line in reader.split(b'\n') {
        let bytes = line?;
        let line = String::from_utf8_lossy(&bytes);
        let mut fields = line.split_ascii_whitespace();
        let Some(ip) = fields.next().and_then(|s| s.parse::<Ipv4Addr>().ok()) else { continue };
        if fields.next() != Some("0x1") {
            continue;
        }
        let Some(flags) = fields.next().and_then(|s| s.strip_prefix("0x")).and_then(|s| u32::from_str_radix(s, 16).ok()) else {
            continue;
        };
        // ATF_COM means the address has been resolved, not that it is online.
        if flags & 2 == 0 {
            continue;
        }
        let Some(address) = fields.next() else { continue };
        let Some(device) = fields.nth(1) else { continue };
        let mut octets = address.split(':');
        let mut mac = [0; 6];
        if !mac.iter_mut().all(|slot| {
            if let Some(value) = octets.next().filter(|s| s.len() == 2).and_then(|s| u8::from_str_radix(s, 16).ok()) {
                *slot = value;
                true
            } else {
                false
            }
        }) || octets.next().is_some()
        {
            continue;
        }
        result.add(ip, mac, device.to_owned(), if flags & 4 != 0 { "永久条目" } else { "已解析" });
        if result.truncated {
            break;
        }
    }
    Ok(result)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn snapshot() -> Result<Snapshot, String> {
    Err("当前系统暂不支持读取局域网邻居缓存。".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arp_keeps_only_resolved_unicast_rows_and_separates_interfaces() {
        let data = b"IP address HW type Flags HW address Mask Device
192.168.1.12 0x1 0x2 02:0a:2b:3c:4d:5e * eth0
192.168.1.12 0x1 0x2 02:0a:2b:3c:4d:5e * eth0
192.168.1.12 0x1 0x6 02:ab:2b:3c:4d:5e * wlan0
192.168.1.2 0x1 0x2 02:01:02:03:04:05 * eth|1
192.168.1.8 0x1 0x0 02:01:02:03:04:05 * eth0
192.168.1.8 0x1 0x2 00:00:00:00:00:00 * eth0
192.168.1.9 0x1 0x2 02:01:02:03:04:05:06 * eth0
192.168.1.10 0x1 0x2 02:01:02:03:04:xx * eth0
192.168.1.11 0x1 0x2 01:01:02:03:04:05 * eth0
192.168.1.255 0x1 0x2 ff:ff:ff:ff:ff:ff * eth0
224.0.0.1 0x1 0x2 02:01:02:03:04:05 * eth0
127.0.0.1 0x1 0x2 02:01:02:03:04:05 * eth0
0.0.0.0 0x1 0x2 02:01:02:03:04:05 * eth0
malformed
";
        let result = read_arp(&data[..]).unwrap();
        assert_eq!(result.rows.len(), 3);
        let report = result.markdown();
        assert!(report.contains("02:0A:2B:3C:4D:5E | eth0 | 已解析"));
        assert!(report.contains("wlan0 | 永久条目"));
        assert!(!report.contains("eth|1"));
        assert!(report.find("192.168.1.2 ").unwrap() < report.find("192.168.1.12 ").unwrap());
    }

    #[test]
    fn empty_snapshot_and_display_limit_are_explicit() {
        let empty = read_arp(&b""[..]).unwrap().markdown();
        assert!(empty.contains("暂时没有") && empty.contains("本机已有记录"));
        let mut snapshot = Snapshot::default();
        for i in 1..=MAX_ROWS + 1 {
            snapshot.add(Ipv4Addr::new(10, 0, 0, i as u8), [2, 1, 2, 3, 4, 5], "eth0".into(), "已解析");
        }
        let report = snapshot.markdown();
        assert!(report.contains("仅显示前"));
        assert_eq!(report.matches("02:01:02:03:04:05").count(), MAX_ROWS);
    }
}
