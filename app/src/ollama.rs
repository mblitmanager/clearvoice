//! Minimal loopback-only Ollama client (std TcpStream, no extra HTTP dependency).
//! Supports server discovery (`GET /api/tags`) and non-streaming chat (`POST /api/chat`).
//! Only localhost endpoints are accepted so meeting notes never leave the machine.

use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

#[derive(Debug, Clone)]
struct Endpoint {
    host_header: String,
    addr: SocketAddr,
    base_path: String,
}

fn parse_loopback(base_url: &str) -> Result<Endpoint, String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("http://")
        .ok_or_else(|| "Endpoint must start with http:// (plain local HTTP on 127.0.0.1)".to_string())?;
    let (authority, base_path) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].trim_end_matches('/').to_string()),
        None => (rest, String::new()),
    };
    if authority.is_empty() {
        return Err("Endpoint is missing a host".into());
    }
    let (host, port) = if authority.starts_with('[') {
        let end = authority
            .find(']')
            .ok_or_else(|| "Invalid IPv6 endpoint".to_string())?;
        let host = &authority[1..end];
        let port = match authority[end + 1..].strip_prefix(':') {
            Some(p) => p.parse::<u16>().map_err(|_| "Invalid port".to_string())?,
            None => 11434,
        };
        (host.to_string(), port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        let port = p.parse::<u16>().map_err(|_| "Invalid port".to_string())?;
        (h.to_string(), port)
    } else {
        (authority.to_string(), 11434)
    };

    let loopback = host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false);
    if !loopback {
        return Err("Only loopback endpoints (127.0.0.1, localhost or ::1) are allowed".into());
    }
    let connect_host = if host.eq_ignore_ascii_case("localhost") {
        "127.0.0.1".to_string()
    } else {
        host.clone()
    };
    let sock = if connect_host.contains(':') {
        format!("[{}]:{}", connect_host, port)
    } else {
        format!("{}:{}", connect_host, port)
    };
    let addr = sock
        .to_socket_addrs()
        .map_err(|e| format!("Invalid endpoint address: {e}"))?
        .next()
        .ok_or_else(|| "Endpoint address did not resolve".to_string())?;
    let host_header = if authority.contains(':') && !authority.starts_with('[') {
        authority.to_string()
    } else {
        format!("{}:{}", if host.contains(':') { format!("[{}]", host) } else { host }, port)
    };
    Ok(Endpoint {
        host_header,
        addr,
        base_path,
    })
}

fn http_request(
    base_url: &str,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Result<String, String> {
    let ep = parse_loopback(base_url)?;
    let timeout = Duration::from_millis(900);
    let mut stream = TcpStream::connect_timeout(&ep.addr, timeout)
        .map_err(|e| format!("Ollama unreachable at {}: {e}", ep.addr))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(90)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let payload = body.unwrap_or("");
    let full_path = format!("{}{}", ep.base_path, path);
    let mut req = format!(
        "{method} {full_path} HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\nConnection: close\r\nUser-Agent: ClearVoice-Local/1.0\r\n",
        ep.host_header
    );
    if !payload.is_empty() {
        req.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            payload.len()
        ));
    }
    req.push_str("\r\n");
    if !payload.is_empty() {
        req.push_str(payload);
    }
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("Could not send request: {e}"))?;

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("Could not read response: {e}"))?;
    if raw.is_empty() {
        return Err("Ollama closed the connection without a response".into());
    }
    let Some(split_at) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return Err("Malformed HTTP response".into());
    };
    let head = String::from_utf8_lossy(&raw[..split_at]).into_owned();
    let body_bytes = &raw[split_at + 4..];
    let status_line = head.lines().next().unwrap_or("");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if !(200..300).contains(&status) {
        let preview: String = String::from_utf8_lossy(body_bytes).trim().chars().take(160).collect();
        return Err(format!("Ollama responded with HTTP {status}: {preview}"));
    }
    let mut chunked = false;
    let mut content_length: Option<usize> = None;
    for line in head.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("transfer-encoding") && v.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            } else if k.eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().ok();
            }
        }
    }
    let body_text = if chunked {
        String::from_utf8_lossy(&decode_chunked(body_bytes)).into_owned()
    } else if let Some(len) = content_length {
        let end = len.min(body_bytes.len());
        String::from_utf8_lossy(&body_bytes[..end]).into_owned()
    } else {
        String::from_utf8_lossy(body_bytes).into_owned()
    };
    Ok(body_text)
}

/// Byte-safe HTTP/1.1 chunked decoder (chunk boundaries may split UTF-8 characters).
fn decode_chunked(mut s: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let Some(line_end) = s.windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_part = s[..line_end].split(|b| *b == b';').next().unwrap_or(&[]);
        let size_text = String::from_utf8_lossy(size_part);
        let Ok(size) = usize::from_str_radix(size_text.trim(), 16) else {
            break;
        };
        if size == 0 {
            break;
        }
        let rest = &s[line_end + 2..];
        if rest.len() < size {
            out.extend_from_slice(rest);
            break;
        }
        out.extend_from_slice(&rest[..size]);
        s = &rest[size..];
        if let Some(stripped) = s.strip_prefix(b"\r\n") {
            s = stripped;
        }
    }
    out
}

fn json_string_field(v: &serde_json::Value, ptr: &str) -> Option<String> {
    v.pointer(ptr).and_then(|x| x.as_str()).map(|s| s.to_string())
}

/// Lists model names exposed by the Ollama server.
pub fn list_models(base_url: &str) -> Result<Vec<String>, String> {
    let body = http_request(base_url, "GET", "/api/tags", None)?;
    let v: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("Invalid JSON from Ollama: {e}"))?;
    let mut out: Vec<String> = Vec::new();
    if let Some(arr) = v.get("models").and_then(|m| m.as_array()) {
        for m in arr {
            if let Some(name) = m
                .get("name")
                .or_else(|| m.get("model"))
                .and_then(|n| n.as_str())
            {
                if !name.is_empty() && !out.iter().any(|x| x == name) {
                    out.push(name.to_string());
                }
            }
        }
    }
    Ok(out)
}

/// Sends a single non-streaming chat completion and returns the assistant text.
pub fn chat(
    base_url: &str,
    model: &str,
    system: &str,
    user: &str,
    temperature: f32,
) -> Result<String, String> {
    let payload = serde_json::json!({
        "model": model,
        "stream": false,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user }
        ],
        "options": { "temperature": temperature.clamp(0.0, 1.0) }
    });
    let body = http_request(
        base_url,
        "POST",
        "/api/chat",
        Some(&payload.to_string()),
    )?;
    let v: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("Invalid JSON from Ollama: {e}"))?;
    if let Some(err) = json_string_field(&v, "/error") {
        return Err(format!("Ollama error: {err}"));
    }
    let content = json_string_field(&v, "/message/content")
        .or_else(|| json_string_field(&v, "/response"))
        .unwrap_or_default();
    let trimmed = content.trim().to_string();
    if trimmed.is_empty() {
        Err("Ollama returned an empty reply".into())
    } else {
        Ok(trimmed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    fn serve_once(response: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 8192];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(&response);
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    #[test]
    fn loopback_only() {
        assert!(parse_loopback("http://127.0.0.1:11434").is_ok());
        assert!(parse_loopback("http://127.0.0.1:11434/").is_ok());
        assert!(parse_loopback("http://localhost:11434").is_ok());
        assert!(parse_loopback("http://[::1]:11434").is_ok());
        assert!(parse_loopback("http://127.0.0.1").unwrap().addr.port() == 11434);
        for bad in [
            "https://127.0.0.1:11434",
            "http://192.168.1.20:11434",
            "http://example.com:11434",
            "http://127.0.0.1.evil.example:11434",
            "http://localhost.evil.example:11434",
            "http://10.0.0.5:11434",
            "not a url",
        ] {
            assert!(parse_loopback(bad).is_err(), "should reject {bad}");
        }
    }

    #[test]
    fn chunked_decoder_handles_split_utf8() {
        // "é" is two bytes; split it across two chunks.
        let bytes = "{\"x\":\"é\"}".as_bytes();
        let split = 7;
        let mut wire = Vec::new();
        wire.extend_from_slice(format!("{:x}\r\n", split).as_bytes());
        wire.extend_from_slice(&bytes[..split]);
        wire.extend_from_slice(b"\r\n");
        wire.extend_from_slice(format!("{:x};ext=1\r\n", bytes.len() - split).as_bytes());
        wire.extend_from_slice(&bytes[split..]);
        wire.extend_from_slice(b"\r\n0\r\n\r\n");
        let decoded = decode_chunked(&wire);
        assert_eq!(String::from_utf8(decoded).unwrap(), "{\"x\":\"é\"}");
    }

    #[test]
    fn lists_models_and_chats_over_loopback() {
        let body = r#"{"models":[{"name":"llama3.2:latest"},{"name":"qwen2.5:3b"}]}"#;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let base = serve_once(resp.into_bytes());
        let models = list_models(&base).unwrap();
        assert_eq!(models, vec!["llama3.2:latest", "qwen2.5:3b"]);

        let body = r#"{"message":{"role":"assistant","content":"Bonjour, voici le résumé."}}"#;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{}\r\n0\r\n\r\n",
            body.len(),
            body
        );
        let base = serve_once(resp.into_bytes());
        let reply = chat(&base, "llama3.2", "system", "question", 0.2).unwrap();
        assert_eq!(reply, "Bonjour, voici le résumé.");

        let body = r#"{"error":"model 'missing' not found"}"#;
        let resp = format!(
            "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let base = serve_once(resp.into_bytes());
        let err = chat(&base, "missing", "system", "question", 0.2).unwrap_err();
        assert!(err.contains("404"));
    }
}
