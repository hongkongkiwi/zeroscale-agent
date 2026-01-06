#[derive(Clone, Debug)]
pub struct DockerClient {
    pub socket_path: String,
}

#[derive(Debug)]
struct DockerResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl DockerClient {
    pub fn new(socket_path: String) -> Self {
        Self { socket_path }
    }

    pub async fn get_version(&self) -> Result<serde_json::Value, String> {
        let resp = self.request("GET", "/version", None).await?;
        if resp.status < 200 || resp.status >= 300 {
            return Err(format!("docker /version failed: {}", resp.status));
        }
        serde_json::from_slice(&resp.body).map_err(|e| format!("docker json: {e}"))
    }

    pub async fn list_containers(&self, all: bool) -> Result<Vec<serde_json::Value>, String> {
        let path = if all {
            "/containers/json?all=1"
        } else {
            "/containers/json"
        };
        let resp = self.request("GET", path, None).await?;
        if resp.status < 200 || resp.status >= 300 {
            return Err(format!("docker list containers failed: {}", resp.status));
        }
        serde_json::from_slice(&resp.body).map_err(|e| format!("docker json: {e}"))
    }

    pub async fn inspect_container(&self, id: &str) -> Result<serde_json::Value, String> {
        let path = format!("/containers/{}/json", id);
        let resp = self.request("GET", &path, None).await?;
        if resp.status < 200 || resp.status >= 300 {
            return Err(format!("docker inspect failed: {}", resp.status));
        }
        serde_json::from_slice(&resp.body).map_err(|e| format!("docker json: {e}"))
    }

    pub async fn create_container(
        &self,
        name: &str,
        body: &serde_json::Value,
    ) -> Result<String, String> {
        let path = format!("/containers/create?name={}", url_encode(name));
        let body = serde_json::to_vec(body).map_err(|e| format!("docker json: {e}"))?;
        let resp = self.request("POST", &path, Some(body)).await?;
        if resp.status < 200 || resp.status >= 300 {
            return Err(format!("docker create failed: {}", resp.status));
        }
        let value: serde_json::Value =
            serde_json::from_slice(&resp.body).map_err(|e| format!("docker json: {e}"))?;
        value
            .get("Id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| "docker create missing id".to_string())
    }

    pub async fn start_container(&self, id: &str) -> Result<(), String> {
        let path = format!("/containers/{}/start", id);
        let resp = self.request("POST", &path, None).await?;
        if resp.status == 304 || (resp.status >= 200 && resp.status < 300) {
            Ok(())
        } else {
            Err(format!("docker start failed: {}", resp.status))
        }
    }

    pub async fn stop_container(&self, id: &str, timeout_secs: u64) -> Result<(), String> {
        let path = format!("/containers/{}/stop?t={}", id, timeout_secs);
        let resp = self.request("POST", &path, None).await?;
        if resp.status == 304 || (resp.status >= 200 && resp.status < 300) {
            Ok(())
        } else {
            Err(format!("docker stop failed: {}", resp.status))
        }
    }

    pub async fn remove_container(&self, id: &str, force: bool) -> Result<(), String> {
        let path = format!("/containers/{}?force={}", id, if force { "1" } else { "0" });
        let resp = self.request("DELETE", &path, None).await?;
        if resp.status >= 200 && resp.status < 300 {
            Ok(())
        } else {
            Err(format!("docker remove failed: {}", resp.status))
        }
    }

    pub async fn pull_image(&self, image: &str, tag: &str) -> Result<(), String> {
        let path = format!(
            "/images/create?fromImage={}&tag={}",
            url_encode(image),
            url_encode(tag)
        );
        let resp = self.request("POST", &path, None).await?;
        if resp.status >= 200 && resp.status < 300 {
            Ok(())
        } else {
            Err(format!("docker pull failed: {}", resp.status))
        }
    }

    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<Vec<u8>>,
    ) -> Result<DockerResponse, String> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::UnixStream;

        let mut stream = UnixStream::connect(&self.socket_path)
            .await
            .map_err(|e| format!("docker connect: {e}"))?;
        let mut request =
            format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n");
        if let Some(ref b) = body {
            request.push_str(&format!(
                "Content-Length: {}\r\nContent-Type: application/json\r\n",
                b.len()
            ));
        }
        request.push_str("\r\n");
        stream
            .write_all(request.as_bytes())
            .await
            .map_err(|e| format!("docker write: {e}"))?;
        if let Some(b) = body {
            stream
                .write_all(&b)
                .await
                .map_err(|e| format!("docker write: {e}"))?;
        }
        let mut buf = Vec::new();
        stream
            .read_to_end(&mut buf)
            .await
            .map_err(|e| format!("docker read: {e}"))?;
        parse_response(&buf).ok_or_else(|| "invalid docker response".to_string())
    }
}

fn parse_response(buf: &[u8]) -> Option<DockerResponse> {
    let mut header_end = None;
    for i in 0..buf.len().saturating_sub(3) {
        if &buf[i..i + 4] == b"\r\n\r\n" {
            header_end = Some(i + 4);
            break;
        }
    }
    let header_end = header_end?;
    let headers_raw = &buf[..header_end];
    let headers_str = String::from_utf8_lossy(headers_raw);
    let mut lines = headers_str.lines();
    let status_line = lines.next()?;
    let status = status_line.split_whitespace().nth(1)?.parse::<u16>().ok()?;
    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    let mut headers = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
        let lower = line.to_ascii_lowercase();
        if let Some(v) = lower.strip_prefix("content-length:") {
            if let Ok(n) = v.trim().parse::<usize>() {
                content_length = Some(n);
            }
        }
        if lower.starts_with("transfer-encoding:") && lower.contains("chunked") {
            chunked = true;
        }
    }
    let body = &buf[header_end..];
    if let Some(n) = content_length {
        if body.len() < n {
            return None;
        }
        return Some(DockerResponse {
            status,
            headers,
            body: body[..n].to_vec(),
        });
    }
    if chunked {
        return decode_chunked(body).map(|b| DockerResponse {
            status,
            headers,
            body: b,
        });
    }
    Some(DockerResponse {
        status,
        headers,
        body: body.to_vec(),
    })
}

fn decode_chunked(mut body: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let mut line_end = None;
        for i in 0..body.len().saturating_sub(1) {
            if &body[i..i + 2] == b"\r\n" {
                line_end = Some(i);
                break;
            }
        }
        let line_end = line_end?;
        let line = std::str::from_utf8(&body[..line_end]).ok()?;
        let size = usize::from_str_radix(line.trim(), 16).ok()?;
        body = &body[line_end + 2..];
        if size == 0 {
            return Some(out);
        }
        if body.len() < size + 2 {
            return None;
        }
        out.extend_from_slice(&body[..size]);
        body = &body[size + 2..];
    }
}

fn url_encode(input: &str) -> String {
    let mut out = String::new();
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'_' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}
