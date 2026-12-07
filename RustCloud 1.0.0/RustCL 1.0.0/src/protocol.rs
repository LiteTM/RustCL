//! PocketCloud v4 wire format, so the official CloudBridge plugins work unchanged.
//! Frame: 4-byte big-endian length + body. Body: JSON array
//! `[packetName, sentTimestamp, ...payload, (requestId), authKey]`, zlib-compressed when encryption is on.
use anyhow::{bail, Context, Result};
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use serde_json::Value;
use std::io::{Read, Write};

pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

pub fn packet(name: &str, payload: Vec<Value>) -> Vec<Value> {
    let mut v = vec![Value::from(name), Value::from(now())];
    v.extend(payload);
    v
}

/// Request/response packets carry the request id after the payload.
pub fn with_id(name: &str, payload: Vec<Value>, request_id: &str) -> Vec<Value> {
    let mut v = packet(name, payload);
    v.push(request_id.into());
    v
}

pub fn encode(mut fields: Vec<Value>, key: &str, compress: bool) -> Result<Vec<u8>> {
    fields.push(key.into());
    let json = serde_json::to_vec(&fields)?;
    let body = if compress {
        let mut e = ZlibEncoder::new(Vec::new(), Compression::new(3));
        e.write_all(&json)?;
        e.finish()?
    } else {
        json
    };
    let mut out = (body.len() as u32).to_be_bytes().to_vec();
    out.extend(body);
    Ok(out)
}

/// Returns the packet name and the fields between the timestamp and the auth key.
pub fn decode(body: &[u8], key: &str, compress: bool) -> Result<(String, Vec<Value>)> {
    let json = if compress {
        let mut out = Vec::new();
        ZlibDecoder::new(body).read_to_end(&mut out).context("zlib")?;
        out
    } else {
        body.to_vec()
    };
    let mut arr: Vec<Value> = serde_json::from_slice(&json).context("not a JSON array")?;
    if arr.len() < 3 {
        bail!("packet too short");
    }
    if arr.pop().as_ref().and_then(Value::as_str) != Some(key) {
        bail!("invalid authentication key");
    }
    let name = arr[0].as_str().context("missing packet name")?.to_string();
    Ok((name, arr.split_off(2)))
}

// PHP-style readers: missing or mistyped fields fall back like PHP casts do.
pub fn s(f: &[Value], i: usize) -> String {
    match f.get(i) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(v) => v.to_string(),
    }
}
pub fn int(f: &[Value], i: usize) -> i64 {
    f.get(i).and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|x| x as i64)).or_else(|| v.as_str()?.parse().ok())).unwrap_or(0)
}
pub fn fl(f: &[Value], i: usize) -> f64 {
    f.get(i).and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok())).unwrap_or(-1.0)
}
pub fn bo(f: &[Value], i: usize) -> bool {
    match f.get(i) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty() && s != "0",
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn roundtrip_both_modes() {
        for compress in [true, false] {
            let p = with_id("ServerStartRequestPacket", vec![json!("Lobby"), json!(2)], "req1");
            let framed = encode(p, "key", compress).unwrap();
            let len = u32::from_be_bytes(framed[..4].try_into().unwrap()) as usize;
            assert_eq!(len, framed.len() - 4);
            let (name, f) = decode(&framed[4..], "key", compress).unwrap();
            assert_eq!(name, "ServerStartRequestPacket");
            assert_eq!((s(&f, 0), int(&f, 1), s(&f, 2)), ("Lobby".into(), 2, "req1".into()));
        }
    }

    #[test]
    fn wrong_key_rejected() {
        let framed = encode(packet("KeepAlivePacket", vec![]), "good", false).unwrap();
        assert!(decode(&framed[4..], "bad", false).is_err());
    }

    #[test]
    fn php_casts() {
        let f = vec![json!("1"), json!(0), json!(null), json!("12")];
        assert!(bo(&f, 0) && !bo(&f, 1) && !bo(&f, 2));
        assert_eq!(int(&f, 3), 12);
        assert_eq!(s(&f, 2), "");
    }
}
