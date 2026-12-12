//! SSCOM 5.13.1 sscom51.ini. Format corroborated by RoninQiu/SerialMate's
//! SscomImporter and young-whites/naoxygen-vitality-device@5f2bdbc0,
//! S520-B-Mechanical_Handle_Code/sscom51.ini (25 populated rows).
use super::{
    import::{decode, Preview},
    *,
};
use std::collections::BTreeMap;

pub(super) fn parse(filename: &str, bytes: &[u8], existing: &[QuickCmd]) -> Result<Preview, String> {
    let decoded = decode(bytes)?;
    let mut keys = BTreeMap::new();
    for line in decoded.lines() {
        if let Some((key, value)) = line.split_once('=') {
            if let Some(id) = key.trim().strip_prefix('N').and_then(|s| s.parse::<u16>().ok()) {
                keys.insert(id, value.strip_prefix(',').unwrap_or(value));
            }
        }
    }
    if !keys.range(1..=99).any(|(_, v)| v.starts_with("H,") || v.starts_with("A,")) {
        return Err(t("未找到 SSCOM 多条发送命令").into());
    }
    let mut preview = Preview {
        source: "SSCOM 5.x",
        filename: filename.into(),
        commands: vec![],
        scripts: 0,
        details: vec![],
        skipped: 0,
        duplicates: 0,
    };
    let ending = if keys.get(&1057) == Some(&"Y") { LineEnding::CrLf } else { LineEnding::None };
    for (&id, value) in keys.range(1..=99) {
        let (mode, payload) = value.split_once(',').unwrap_or((value, ""));
        let hex = mode == "H";
        if payload.is_empty() || !matches!(mode, "H" | "A") || (hex && (!payload.is_ascii() || parse_hex(payload).map_or(true, |b| b.is_empty()))) {
            preview.skipped += 1;
            preview.details.push(format!("N{id} · {}", t("空数据或无效格式")));
            continue;
        }
        let meta = keys.get(&(id + 100)).and_then(|m| m.split_once(',')).map(|(_, v)| v).unwrap_or("");
        let (name, delay) = meta.rsplit_once(',').unwrap_or((meta, ""));
        let cmd = QuickCmd {
            name: if name.trim().is_empty() { format!("SSCOM #{id}") } else { name.into() },
            payload: payload.into(),
            hex,
            encoding: (!hex).then_some(Encoding::Gbk),
            ending: Some(if hex { LineEnding::None } else { ending }),
            interval_ms: delay.trim().parse().ok(),
            target: None,
        };
        if existing.contains(&cmd) || preview.commands.contains(&cmd) {
            preview.duplicates += 1;
            preview.details.push(format!("N{id} · {} · {}", t("重复"), cmd.name));
        } else {
            preview.commands.push(cmd);
        }
    }
    Ok(preview)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_roundtrip_and_send() {
        let src = "N102=0,数据,1000\r\nN2=H,55 AA 06 00\r\nN1=A,测,试  \r\nN101=0,轮询,25\r\nN3=H,无效\r\nN4=A,\r\nN1057=,Y";
        let gbk = Encoding::Gbk.encode(src);
        let mut group: CmdGroup = serde_json::from_str(r#"{"name":"g","cmds":[{"name":"old","payload":"x"}]}"#).unwrap();
        let preview = parse("sscom51.ini", &gbk, &group.cmds).unwrap();
        assert_eq!((preview.commands.len(), preview.skipped), (2, 2));
        preview.append(&mut group);
        let group: CmdGroup = serde_json::from_str(&serde_json::to_string(&group).unwrap()).unwrap();
        assert_eq!(group.cmds[0].bytes(Encoding::Utf8, LineEnding::Lf).unwrap(), b"x\n");
        assert_eq!(group.cmds[1].bytes(Encoding::Utf8, LineEnding::None).unwrap(), Encoding::Gbk.encode("测,试  \r\n"));
        assert_eq!(group.cmds[1].interval_ms, Some(25));
        assert_eq!(group.cmds[2].bytes(Encoding::Utf8, LineEnding::CrLf).unwrap(), [0x55, 0xaa, 6, 0]);
        assert_eq!(parse("sscom51.ini", &gbk, &group.cmds).unwrap().duplicates, 2);
        assert!(parse("other.ini", b"N1080=,COM7", &[]).is_err());
    }
}
