//! OpenAI-compatible LLM client for FreeLLMAPI, LM Studio, llama.cpp.
//! Only loopback endpoints are accepted so meeting notes never leave the machine.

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
        .ok_or_else(|| "Endpoint must start with http://".to_string())?;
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
            None => 80,
        };
        (host.to_string(), port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        let port = p.parse::<u16>().map_err(|_| "Invalid port".to_string())?;
        (h.to_string(), port)
    } else {
        (authority.to_string(), 80)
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
    api_key: &str,
) -> Result<String, String> {
    let ep = parse_loopback(base_url)?;
    let timeout = Duration::from_millis(900);
    let mut stream = TcpStream::connect_timeout(&ep.addr, timeout)
        .map_err(|e| format!("LLM server unreachable at {}: {e}", ep.addr))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(90)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let payload = body.unwrap_or("");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\nConnection: close\r\nUser-Agent: ClearVoice-Local/1.0\r\n",
        ep.host_header
    );
    if !api_key.is_empty() {
        req.push_str(&format!("Authorization: Bearer {}\r\n", api_key));
    }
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
        return Err("Server closed the connection without a response".into());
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
        return Err(format!("Server responded with HTTP {status}: {preview}"));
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

fn normalize_base(base: &str) -> String {
    let trimmed = base.trim().trim_end_matches('/');
    trimmed
        .strip_suffix("/v1")
        .map(|s| s.trim_end_matches('/'))
        .unwrap_or(trimmed)
        .to_string()
}

fn api_path(kind: &str) -> String {
    format!("/v1/{}", kind)
}

/// Lists model names exposed by an OpenAI-compatible server.
pub fn list_models(base_url: &str, api_key: &str) -> Result<Vec<String>, String> {
    let base = normalize_base(base_url);
    let path = api_path("models");
    let body = http_request(&base, "GET", &path, None, api_key)?;
    let v: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("Invalid JSON: {e}"))?;
    let mut out: Vec<String> = Vec::new();
    if let Some(arr) = v.get("data").and_then(|m| m.as_array()) {
        for m in arr {
            if let Some(name) = m.get("id").and_then(|n| n.as_str()) {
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
    api_key: &str,
) -> Result<String, String> {
    let payload = serde_json::json!({
        "model": model,
        "stream": false,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user }
        ],
        "temperature": temperature.clamp(0.0, 1.0)
    });
    let base = normalize_base(base_url);
    let path = api_path("chat/completions");
    let body = http_request(&base, "POST", &path, Some(&payload.to_string()), api_key)?;
    let v: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("Invalid JSON: {e}"))?;
    if let Some(err) = v.pointer("/error/message").and_then(|x| x.as_str()) {
        return Err(format!("LLM error: {err}"));
    }
    let content = v.pointer("/choices/0/message/content")
        .and_then(|x| x.as_str())
        .unwrap_or_default();
    let trimmed = content.trim().to_string();
    if trimmed.is_empty() {
        Err("LLM returned an empty reply".into())
    } else {
        Ok(trimmed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_base_with_v1() {
        let base = normalize_base("http://127.0.0.1:31415/v1");
        assert_eq!(base, "http://127.0.0.1:31415");

        let base2 = normalize_base("http://localhost:1234/v1");
        assert_eq!(base2, "http://localhost:1234");

        let base3 = normalize_base("http://127.0.0.1:8080/v1");
        assert_eq!(base3, "http://127.0.0.1:8080");
    }

    #[test]
    fn test_normalize_base_without_v1() {
        let base = normalize_base("http://127.0.0.1:31415");
        assert_eq!(base, "http://127.0.0.1:31415");

        let base2 = normalize_base("http://127.0.0.1:31415/");
        assert_eq!(base2, "http://127.0.0.1:31415");

        let base3 = normalize_base("http://127.0.0.1:31415/v1/");
        assert_eq!(base3, "http://127.0.0.1:31415");

        let base4 = normalize_base("http://127.0.0.1:31415/proxy/v1");
        assert_eq!(base4, "http://127.0.0.1:31415/proxy");
    }

    #[test]
    fn test_api_path() {
        let path1 = api_path("models");
        assert_eq!(path1, "/v1/models");

        let path2 = api_path("chat/completions");
        assert_eq!(path2, "/v1/chat/completions");
    }

    #[test]
    fn test_loopback_only() {
        assert!(parse_loopback("http://127.0.0.1:11434").is_ok());
        assert!(parse_loopback("http://localhost:11434").is_ok());
        assert!(parse_loopback("http://[::1]:11434").is_ok());
        assert!(parse_loopback("http://127.0.0.1:1234").unwrap().addr.port() == 1234);
        assert!(parse_loopback("http://127.0.0.1").unwrap().addr.port() == 80);
        for bad in [
            "https://127.0.0.1:11434",
            "http://192.168.1.20:11434",
            "http://example.com:11434",
        ] {
            assert!(parse_loopback(bad).is_err());
        }
    }

    #[test]
    fn test_non_loopback_rejected() {
        assert!(parse_loopback("http://192.168.1.20:11434").is_err());
        assert!(parse_loopback("http://example.com:11434").is_err());
    }
    #[test]
    fn test_mock_server_models_and_chat() {
        use std::sync::{Arc, Mutex};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let seen_srv = seen.clone();
        let srv = std::thread::spawn(move || {
            for idx in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                let mut raw: Vec<u8> = Vec::new();
                let mut buf = [0u8; 1024];
                let header_end;
                loop {
                    let n = stream.read(&mut buf).unwrap();
                    assert!(n > 0, "connection closed before headers");
                    raw.extend_from_slice(&buf[..n]);
                    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = pos + 4;
                        break;
                    }
                }
                let head = String::from_utf8_lossy(&raw[..header_end]).to_string();
                let content_len = head
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        if k.eq_ignore_ascii_case("content-length") {
                            v.trim().parse::<usize>().ok()
                        } else {
                            None
                        }
                    })
                    .unwrap_or(0);
                while raw.len() < header_end + content_len {
                    let n = stream.read(&mut buf).unwrap();
                    assert!(n > 0, "connection closed before body");
                    raw.extend_from_slice(&buf[..n]);
                }
                let req = String::from_utf8_lossy(&raw).to_string();
                seen_srv.lock().unwrap().push(req.clone());
                let body = if idx == 0 {
                    r#"{"data":[{"id":"auto"},{"id":"local/model"}]}"#
                } else {
                    r#"{"choices":[{"message":{"role":"assistant","content":"Bonjour depuis le mock"}}]}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
        });

        let base = format!("http://127.0.0.1:{port}/v1");
        let models = list_models(&base, "secret-key").expect("list_models should succeed");
        assert_eq!(models, vec!["auto".to_string(), "local/model".to_string()]);
        let reply = chat(&base, "auto", "system prompt", "Bonjour ?", 0.2, "secret-key")
            .expect("chat should succeed");
        assert_eq!(reply, "Bonjour depuis le mock");
        srv.join().unwrap();

        let reqs = seen.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        assert!(reqs[0].starts_with("GET /v1/models HTTP/1.1"), "got: {}", &reqs[0][..60.min(reqs[0].len())]);
        assert!(reqs[0].contains("Authorization: Bearer secret-key"));
        assert!(reqs[1].starts_with("POST /v1/chat/completions HTTP/1.1"));
        assert!(reqs[1].contains("Authorization: Bearer secret-key"));
        assert!(reqs[1].contains("\"model\":\"auto\""));
        assert!(reqs[1].contains("Bonjour ?"));
        assert!(reqs[1].contains("system prompt"));
    }

    /// Optional live check against a real server. Run with:
    /// CLEARVOICE_TEST_API_BASE=http://127.0.0.1:31415/v1 CLEARVOICE_TEST_API_KEY=... \
    ///   cargo test live_endpoint -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_endpoint_models_and_chat() {
        let base = std::env::var("CLEARVOICE_TEST_API_BASE")
            .unwrap_or_else(|_| "http://127.0.0.1:31415/v1".to_string());
        let key = std::env::var("CLEARVOICE_TEST_API_KEY").unwrap_or_default();
        let models = list_models(&base, &key).expect("live list_models failed");
        println!("live models: {}", models.len());
        assert!(!models.is_empty(), "live endpoint listed no models");
        let reply = chat(
            &base,
            "auto",
            "You are a concise assistant. Reply in one short sentence.",
            "Reply with the single word ready.",
            0.0,
            &key,
        )
        .expect("live chat failed");
        println!("live reply: {reply}");
        assert!(!reply.trim().is_empty());
    }

}