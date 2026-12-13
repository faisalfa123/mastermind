//! Integration API Engine (`src/api/integration.rs`) & Centralized Reverse Proxy (`/p/<slug>/`, `/p/app-<PORT>/`).
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Cursor, Read, Write};
use std::net::TcpStream;
use std::time::Duration;
use tiny_http::{Header, Method, Request, Response, StatusCode};

use crate::{executor, store};
use subtle::ConstantTimeEq;

pub type Resp = Response<Cursor<Vec<u8>>>;

pub fn hdr(k: &str, v: &str) -> Header {
    Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap()
}

pub fn json_resp(code: u16, v: Value) -> Resp {
    let body = serde_json::to_vec(&v).unwrap_or_else(|_| b"{}".to_vec());
    Response::new(
        StatusCode(code),
        vec![
            hdr("Content-Type", "application/json"),
            hdr("Access-Control-Allow-Origin", "*"),
            hdr("Access-Control-Allow-Headers", "Content-Type, X-CSRF, X-Bumiayu-Bridge-Token, X-Bumiayu-Hall-Token"),
            hdr("Access-Control-Allow-Methods", "GET, POST, OPTIONS"),
        ],
        Cursor::new(body),
        None,
        None,
    )
}

pub fn verify_bridge_token(req: &Request, st: &mut store::Store) -> bool {
    let token_hdr = req.headers().iter()
        .find(|h| {
            h.field.as_str().as_str().eq_ignore_ascii_case("X-Bumiayu-Bridge-Token")
                || h.field.as_str().as_str().eq_ignore_ascii_case("X-Bumiayu-Hall-Token")
        })
        .map(|h| h.value.as_str())
        .unwrap_or("");
    let tok = st.state.hall_token.get_or_insert_with(|| hex::encode(rand::random::<[u8; 24]>())).clone();
    let _ = st.save();
    !token_hdr.is_empty() && bool::from(token_hdr.as_bytes().ct_eq(tok.as_bytes()))
}

/// Lightweight TCP port healthcheck (300ms timeout) for local WebApps.
pub fn check_port_health(port: u16) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
}

/// `GET /api/v1/integration/manifest` — Read-Only manifest of active GUI WebApps for Bumiayu Hall.
pub fn handle_manifest(apps: Vec<(String, store::Installed)>) -> Resp {
    let list: Vec<Value> = apps.into_iter()
        .filter(|(id, a)| executor::validate_webapp(id, a.port).is_ok())
        .map(|(id, a)| {
            let st = executor::control_service(&id, "status").unwrap_or_else(|_| "inactive".into());
            let running = st == "active";
            let healthy = if running { check_port_health(a.port) } else { false };
            json!({
                "name": id,
                "slug": id,
                "port": a.port,
                "proxy_path": format!("/p/{}/", id),
                "status": st,
                "running": running,
                "healthy": healthy,
                "icon": "globe"
            })
        })
        .collect();
    json_resp(200, json!({
        "version": env!("CARGO_PKG_VERSION"),
        "apps": list
    }))
}

/// `GET /api/v1/integration/events` — SSE snapshot for Bumiayu Hall real-time status.
pub fn handle_events(apps: Vec<(String, store::Installed)>) -> Resp {
    let list: Vec<Value> = apps.into_iter()
        .filter(|(id, a)| executor::validate_webapp(id, a.port).is_ok())
        .map(|(id, a)| {
            let st = executor::control_service(&id, "status").unwrap_or_else(|_| "inactive".into());
            let running = st == "active";
            json!({
                "slug": id,
                "port": a.port,
                "status": st,
                "running": running,
                "healthy": if running { check_port_health(a.port) } else { false }
            })
        })
        .collect();
    let payload = format!("event: manifest\ndata: {}\n\n", json!({ "apps": list }));
    Response::new(
        StatusCode(200),
        vec![
            hdr("Content-Type", "text/event-stream"),
            hdr("Cache-Control", "no-cache"),
            hdr("Access-Control-Allow-Origin", "*"),
        ],
        Cursor::new(payload.into_bytes()),
        None,
        None,
    )
}

/// `POST /api/v1/integration/control` — Execution-Only (`start|stop|restart`) via `executor.rs`.
pub fn handle_control(slug: &str, action: &str) -> Resp {
    if !matches!(action, "start" | "stop" | "restart") {
        return json_resp(400, json!({ "error": "invalid action (only start|stop|restart)" }));
    }
    match executor::control_service(slug, action) {
        Ok(msg) => json_resp(200, json!({ "ok": true, "slug": slug, "action": action, "message": msg })),
        Err(e) => json_resp(422, json!({ "error": e })),
    }
}

/// Resolves `/p/<slug_or_app_port>` strictly against registered apps in `st.state.apps` (SSRF-safe).
pub fn resolve_proxy_target(segment: &str, apps: &BTreeMap<String, store::Installed>) -> Option<(u16, String)> {
    if segment.is_empty() {
        return None;
    }
    if let Some(port_str) = segment.strip_prefix("app-") {
        if let Ok(port) = port_str.parse::<u16>() {
            if port > 0 && apps.values().any(|a| a.port == port || a.internal_port == Some(port)) {
                return Some((port, format!("/p/{segment}")));
            }
        }
        return None;
    }
    apps.get(segment)
        .filter(|a| a.port > 0)
        .map(|a| (a.port, format!("/p/{segment}")))
}

/// Extracts `<segment>` from a `Referer` header pointing at `.../p/<segment>/...`.
pub fn extract_referer_segment(referer: &str) -> Option<String> {
    let idx = referer.find("/p/")?;
    let rest = &referer[idx + 3..];
    let seg = rest.split(['/', '?', '#']).next().unwrap_or("");
    if seg.is_empty() { None } else { Some(seg.to_string()) }
}

/// Injects a lightweight JS shim right after `<head>` to rewrite root-relative `fetch`, `XHR`, and `WebSocket` URLs.
pub fn inject_html_shim(html: &str, prefix: &str) -> String {
    let p = prefix.trim_end_matches('/');
    let shim = format!(
        r#"<script>(function(){{var P={p:?};function rw(u){{if(typeof u==='string'&&u.startsWith('/')&&!u.startsWith('//')&&!u.startsWith(P+'/')&&u!==P)return P+u;return u;}}var f=window.fetch;if(f){{window.fetch=function(i,n){{if(typeof i==='string')i=rw(i);else if(i&&typeof i.url==='string'){{try{{var u=new URL(i.url,location.href);if(u.origin===location.origin&&u.pathname.startsWith('/')&&!u.pathname.startsWith(P+'/'))i=new Request(P+u.pathname+u.search,i);}}catch(e){{}}}}return f.call(this,i,n);}};}}var xo=XMLHttpRequest.prototype.open;XMLHttpRequest.prototype.open=function(){{var a=Array.prototype.slice.call(arguments);a[1]=rw(a[1]);return xo.apply(this,a);}};var WS=window.WebSocket;if(WS){{window.WebSocket=function(u,pr){{if(typeof u==='string'){{try{{var x=new URL(u,location.href);if(x.host===location.host&&x.pathname.startsWith('/')&&!x.pathname.startsWith(P+'/')){{x.pathname=P+x.pathname;u=x.toString();}}}}catch(e){{u=rw(u);}}}}return pr!==undefined?new WS(u,pr):new WS(u);}};window.WebSocket.prototype=WS.prototype;window.WebSocket.CONNECTING=WS.CONNECTING;window.WebSocket.OPEN=WS.OPEN;window.WebSocket.CLOSING=WS.CLOSING;window.WebSocket.CLOSED=WS.CLOSED;}}}})();</script>"#
    );
    let lower = html.to_ascii_lowercase();
    if let Some(pos) = lower.find("<head") {
        if let Some(close) = lower[pos..].find('>') {
            let insert_at = pos + close + 1;
            let mut out = String::with_capacity(html.len() + shim.len());
            out.push_str(&html[..insert_at]);
            out.push_str(&shim);
            out.push_str(&html[insert_at..]);
            return out;
        }
    }
    format!("{shim}{html}")
}

fn is_websocket_upgrade(req: &Request) -> bool {
    req.headers().iter().any(|h| {
        h.field.as_str().as_str().eq_ignore_ascii_case("Upgrade")
            && h.value.as_str().eq_ignore_ascii_case("websocket")
    })
}

/// Raw bidirectional TCP tunnel for WebSocket upgrades (`Upgrade: websocket`) using 8KB stack buffers.
fn serve_websocket(req: Request, port: u16, target_path: &str) {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut upstream = match TcpStream::connect_timeout(&addr, Duration::from_secs(3)) {
        Ok(s) => s,
        Err(e) => {
            let _ = req.respond(json_resp(502, json!({ "error": format!("ws upstream unreachable: {e}") })));
            return;
        }
    };
    let _ = upstream.set_nodelay(true);

    let mut raw_req = format!("GET {target_path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n");
    for h in req.headers() {
        let k = h.field.as_str().as_str();
        if k.eq_ignore_ascii_case("Host") {
            continue;
        }
        raw_req.push_str(&format!("{k}: {}\r\n", h.value.as_str()));
    }
    raw_req.push_str("\r\n");
    if upstream.write_all(raw_req.as_bytes()).is_err() {
        let _ = req.respond(json_resp(502, json!({ "error": "ws upstream write failed" })));
        return;
    }

    let mut reader = BufReader::new(match upstream.try_clone() {
        Ok(s) => s,
        Err(_) => {
            let _ = req.respond(json_resp(502, json!({ "error": "ws clone failed" })));
            return;
        }
    });
    let mut status_line = String::new();
    if reader.read_line(&mut status_line).is_err() || !status_line.contains("101") {
        let _ = req.respond(json_resp(502, json!({ "error": "ws upstream rejected upgrade" })));
        return;
    }

    let mut resp_headers = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if let Ok(h) = Header::from_bytes(k.trim().as_bytes(), v.trim().as_bytes()) {
                resp_headers.push(h);
            }
        }
    }

    let resp = Response::new(StatusCode(101), resp_headers, Cursor::new(Vec::<u8>::new()), Some(0), None);
    let mut client_stream = req.upgrade("websocket", resp);

    let buffered = reader.buffer().to_vec();
    if !buffered.is_empty() {
        let _ = client_stream.write_all(&buffered);
    }
    let mut up_read = reader.into_inner();
    let mut up_write = upstream;
    let _ = up_read.set_read_timeout(Some(Duration::from_millis(20)));
    let _ = up_write.set_write_timeout(Some(Duration::from_secs(30)));

    let mut buf_c2u = [0u8; 8192];
    let mut buf_u2c = [0u8; 8192];
    loop {
        let mut progressed = false;
        match up_read.read(&mut buf_u2c) {
            Ok(0) => break,
            Ok(n) => {
                if client_stream.write_all(&buf_u2c[..n]).is_err() { break; }
                let _ = client_stream.flush();
                progressed = true;
            }
            Err(ref e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
        match client_stream.read(&mut buf_c2u) {
            Ok(0) => break,
            Ok(n) => {
                if up_write.write_all(&buf_c2u[..n]).is_err() { break; }
                let _ = up_write.flush();
                progressed = true;
            }
            Err(ref e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
        if !progressed {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Centralized Reverse Proxy for `/p/<slug>/...` & `/p/app-<PORT>/...`:
/// - HTML JS-Shim injection (`fetch`, `XHR`, `WebSocket`)
/// - Direct streaming without full-body RAM buffering (safe for `MemoryMax=48M`)
/// - Range / 206 Partial Content forwarding
/// - WebSocket Upgrade support
pub fn serve_proxy(mut req: Request, port: u16, target_path_and_query: &str, prefix: &str) {
    let clean_path = if target_path_and_query.starts_with('/') {
        target_path_and_query.to_string()
    } else {
        format!("/{target_path_and_query}")
    };

    if is_websocket_upgrade(&req) {
        serve_websocket(req, port, &clean_path);
        return;
    }

    let target = format!("http://127.0.0.1:{port}{clean_path}");
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .redirects(0)
        .build();

    let method_str = match req.method() {
        Method::Get => "GET",
        Method::Post => "POST",
        Method::Put => "PUT",
        Method::Delete => "DELETE",
        Method::Patch => "PATCH",
        Method::Head => "HEAD",
        Method::Options => "OPTIONS",
        _ => {
            let _ = req.respond(json_resp(405, json!({ "error": "proxy method not supported" })));
            return;
        }
    };

    let mut ureq_req = agent.request(method_str, &target).set("Accept-Encoding", "identity");
    for h in req.headers() {
        let k = h.field.as_str().as_str();
        if k.eq_ignore_ascii_case("Host")
            || k.eq_ignore_ascii_case("Accept-Encoding")
            || k.eq_ignore_ascii_case("Connection")
            || k.eq_ignore_ascii_case("Content-Length")
        {
            continue;
        }
        ureq_req = ureq_req.set(k, h.value.as_str());
    }

    let res = if matches!(req.method(), Method::Post | Method::Put | Method::Patch) {
        let mut body = Vec::new();
        let _ = req.as_reader().take(8 << 20).read_to_end(&mut body);
        ureq_req.send_bytes(&body)
    } else {
        ureq_req.call()
    };

    let upstream_resp = match res {
        Ok(r) => r,
        Err(ureq::Error::Status(_, r)) => r,
        Err(e) => {
            let _ = req.respond(json_resp(502, json!({ "error": format!("upstream unreachable: {e}") })));
            return;
        }
    };

    let status = upstream_resp.status();
    let ct = upstream_resp.header("Content-Type").unwrap_or("application/octet-stream").to_string();
    let is_html = ct.to_ascii_lowercase().contains("text/html");

    let mut out_headers: Vec<Header> = Vec::new();
    for name in upstream_resp.headers_names() {
        if name.eq_ignore_ascii_case("Transfer-Encoding")
            || name.eq_ignore_ascii_case("Connection")
            || name.eq_ignore_ascii_case("X-Frame-Options")
            || name.eq_ignore_ascii_case("Content-Security-Policy")
            || (is_html && (name.eq_ignore_ascii_case("Content-Length") || name.eq_ignore_ascii_case("Content-Encoding")))
        {
            continue;
        }
        for val in upstream_resp.all(&name) {
            let final_val = if name.eq_ignore_ascii_case("Location") && val.starts_with('/') && !val.starts_with(prefix) {
                format!("{prefix}{val}")
            } else {
                val.to_string()
            };
            if let Ok(h) = Header::from_bytes(name.as_bytes(), final_val.as_bytes()) {
                out_headers.push(h);
            }
        }
    }
    out_headers.push(hdr("Content-Security-Policy", "frame-ancestors 'self' http://127.0.0.1:* http://localhost:* http://100.*"));

    if is_html {
        let mut raw = Vec::new();
        let _ = upstream_resp.into_reader().take(4 << 20).read_to_end(&mut raw);
        let html = String::from_utf8_lossy(&raw);
        let injected = inject_html_shim(&html, prefix);
        let bytes = injected.into_bytes();
        let len = bytes.len();
        let resp = Response::new(StatusCode(status), out_headers, Cursor::new(bytes), Some(len), None);
        let _ = req.respond(resp);
    } else {
        let content_len = upstream_resp.header("Content-Length").and_then(|v| v.parse::<usize>().ok());
        let reader = upstream_resp.into_reader();
        let resp = Response::new(StatusCode(status), out_headers, reader, content_len, None);
        let _ = req.respond(resp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_installed(port: u16) -> store::Installed {
        store::Installed {
            version: "1.0.0".into(),
            sha256: String::new(),
            installed_at: 0,
            priority: 50,
            repo: "owner/app".into(),
            port,
            memory_max_mb: 64,
            cpu_quota_pct: 50,
            autostart: true,
            verified: true,
            envs: vec![],
            extra_args: vec![],
            is_external: false,
            prev_version: None,
            warnings: vec![],
            language: "rust".into(),
            sandbox_tools: vec![],
            folder_paths: vec![],
            internal_port: None,
            keep_alive: false,
        }
    }

    #[test]
    fn shim_injected_after_head() {
        let html = "<!doctype html><html><head><title>App</title></head><body>Hi</body></html>";
        let out = inject_html_shim(html, "/p/app-8989");
        assert!(out.contains("<head><script>"));
        assert!(out.contains("\"/p/app-8989\""));
        assert!(out.contains("window.fetch"));
        assert!(out.contains("XMLHttpRequest.prototype.open"));
        assert!(out.contains("window.WebSocket"));
    }

    #[test]
    fn resolve_target_blocks_unregistered_ports() {
        let mut apps = BTreeMap::new();
        apps.insert("senandung".into(), dummy_installed(8989));
        assert_eq!(resolve_proxy_target("senandung", &apps), Some((8989, "/p/senandung".into())));
        assert_eq!(resolve_proxy_target("app-8989", &apps), Some((8989, "/p/app-8989".into())));
        assert_eq!(resolve_proxy_target("app-9999", &apps), None);
        assert_eq!(resolve_proxy_target("unknown", &apps), None);
    }

    #[test]
    fn referer_segment_extraction() {
        assert_eq!(
            extract_referer_segment("http://100.79.122.76:1001/p/app-8989/playlist?id=1"),
            Some("app-8989".into())
        );
        assert_eq!(
            extract_referer_segment("https://100.79.122.76:8443/p/senandung/"),
            Some("senandung".into())
        );
        assert_eq!(extract_referer_segment("https://100.79.122.76:8443/"), None);
    }
}
