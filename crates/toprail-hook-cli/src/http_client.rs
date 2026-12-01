use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

const MAX_RESPONSE_BYTES: usize = 1024 * 1024; // 1 MiB safety cap

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub elapsed_ms: f64,
}

/// Sends an authenticated `GET` request strictly to `127.0.0.1:<port><path>`.
pub fn loopback_get(
    port: u16,
    token: &str,
    path: &str,
    connect_timeout: Duration,
    io_timeout: Duration,
) -> io::Result<HttpResponse> {
    loopback_request(
        "GET",
        port,
        token,
        path,
        None,
        &[],
        connect_timeout,
        io_timeout,
    )
}

/// Sends an authenticated `POST` JSON request strictly to `127.0.0.1:<port><path>`.
#[allow(clippy::too_many_arguments)]
pub fn loopback_post_json(
    port: u16,
    token: &str,
    path: &str,
    body: &[u8],
    extra_headers: &[(&str, &str)],
    connect_timeout: Duration,
    io_timeout: Duration,
) -> io::Result<HttpResponse> {
    loopback_request(
        "POST",
        port,
        token,
        path,
        Some(body),
        extra_headers,
        connect_timeout,
        io_timeout,
    )
}

#[allow(clippy::too_many_arguments)]
fn loopback_request(
    method: &str,
    port: u16,
    token: &str,
    path: &str,
    body: Option<&[u8]>,
    extra_headers: &[(&str, &str)],
    connect_timeout: Duration,
    io_timeout: Duration,
) -> io::Result<HttpResponse> {
    let started = Instant::now();
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
    let mut stream = TcpStream::connect_timeout(&addr, connect_timeout)?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(connect_timeout));
    let _ = stream.set_read_timeout(Some(io_timeout));

    let mut request = String::with_capacity(256);
    request.push_str(method);
    request.push(' ');
    request.push_str(path);
    request.push_str(" HTTP/1.1\r\n");
    request.push_str(&format!("Host: 127.0.0.1:{port}\r\n"));
    request.push_str(&format!("Authorization: Bearer {token}\r\n"));
    request.push_str("Connection: close\r\n");

    for (name, value) in extra_headers {
        // Guard against CRLF header injection.
        if !name.contains(['\r', '\n']) && !value.contains(['\r', '\n']) {
            request.push_str(name);
            request.push_str(": ");
            request.push_str(value);
            request.push_str("\r\n");
        }
    }

    if let Some(payload) = body {
        request.push_str("Content-Type: application/json\r\n");
        request.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    request.push_str("\r\n");

    stream.write_all(request.as_bytes())?;
    if let Some(payload) = body {
        stream.write_all(payload)?;
    }
    stream.flush()?;

    let mut raw = Vec::with_capacity(1024);
    let mut limited = stream.take((MAX_RESPONSE_BYTES + 1) as u64);
    limited.read_to_end(&mut raw)?;
    if raw.len() > MAX_RESPONSE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "response exceeds safety cap",
        ));
    }

    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    parse_http_response(&raw, elapsed_ms)
}

fn parse_http_response(raw: &[u8], elapsed_ms: f64) -> io::Result<HttpResponse> {
    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "malformed HTTP response"))?;

    let head = std::str::from_utf8(&raw[..header_end])
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "non-UTF8 HTTP headers"))?;
    let mut lines = head.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing HTTP status line"))?;

    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid HTTP status code"))?;

    let mut is_chunked = false;
    let mut content_length: Option<usize> = None;

    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let name_lower = name.trim().to_ascii_lowercase();
            let val_trimmed = value.trim();
            if name_lower == "transfer-encoding"
                && val_trimmed.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            } else if name_lower == "content-length" {
                content_length = val_trimmed.parse::<usize>().ok();
            }
        }
    }

    let body_slice = &raw[header_end + 4..];
    let body = if is_chunked {
        decode_chunked_body(body_slice)?
    } else if let Some(len) = content_length {
        body_slice[..len.min(body_slice.len())].to_vec()
    } else {
        body_slice.to_vec()
    };

    Ok(HttpResponse {
        status,
        body,
        elapsed_ms,
    })
}

fn decode_chunked_body(mut data: &[u8]) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    while let Some(crlf) = data.windows(2).position(|w| w == b"\r\n") {
        let size_str = std::str::from_utf8(&data[..crlf])
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid chunk size"))?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let chunk_len = usize::from_str_radix(size_str, 16)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid hex chunk size"))?;
        data = &data[crlf + 2..];
        if chunk_len == 0 {
            break;
        }
        if data.len() < chunk_len {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated chunked body",
            ));
        }
        out.extend_from_slice(&data[..chunk_len]);
        data = &data[chunk_len..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    Ok(out)
}
