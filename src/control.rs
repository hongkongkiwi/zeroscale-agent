use crate::config::ControlConfig;
use crate::dispatch::ControlProcessor;
use crate::envelope::{parse_and_verify_with, EnvelopeVerifier};
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response};
use hyper_util::rt::TokioIo;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::WebPkiClientVerifier;
use rustls::{RootCertStore, ServerConfig};
use sha2::Digest;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(target_os = "linux")]
use std::os::unix::prelude::AsRawFd;
use std::path::Path;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

pub fn start_unix_socket(
    cfg: &ControlConfig,
    verifier: Arc<dyn EnvelopeVerifier + Send + Sync>,
    processor: Arc<dyn ControlProcessor + Send + Sync>,
) -> Result<(), String> {
    let path = Path::new(&cfg.unix_socket_path);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;
    }
    if path.exists() {
        fs::remove_file(path).map_err(|e| format!("remove unix socket: {e}"))?;
    }
    let listener = UnixListener::bind(path).map_err(|e| format!("bind unix socket: {e}"))?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o660))
        .map_err(|e| format!("chmod unix socket: {e}"))?;
    #[cfg(target_os = "linux")]
    if let Some(gid) = cfg.unix_socket_gid {
        unsafe {
            use std::ffi::CString;
            if let Ok(cpath) = CString::new(cfg.unix_socket_path.clone()) {
                libc::chown(cpath.as_ptr(), !0 as libc::uid_t, gid as libc::gid_t);
            }
        }
    }

    let cfg = cfg.clone();
    let processor = processor.clone();
    std::thread::spawn(move || loop {
        if let Ok((stream, _addr)) = listener.accept() {
            if let Err(err) = check_peer(&stream, &cfg) {
                let _ = write_error(&stream, &format!("peer check failed: {err}"));
                continue;
            }
            let _ = handle_unix_stream(
                stream,
                verifier.clone(),
                processor.clone(),
                cfg.max_body_bytes,
            );
        }
    });
    Ok(())
}

pub fn start_https(
    cfg: &ControlConfig,
    verifier: Arc<dyn EnvelopeVerifier + Send + Sync>,
    processor: Arc<dyn ControlProcessor + Send + Sync>,
) -> Result<(), String> {
    let cfg = cfg.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        rt.block_on(async move {
            let server_cfg = build_tls_config(&cfg).expect("tls config");
            let acceptor = TlsAcceptor::from(Arc::new(server_cfg));
            let listener = TcpListener::bind(&cfg.https_listen)
                .await
                .expect("bind https");

            loop {
                let (stream, _) = match listener.accept().await {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                let acceptor = acceptor.clone();
                let verifier = verifier.clone();
                let processor = processor.clone();
                let cfg = cfg.clone();
                tokio::spawn(async move {
                    let tls = match acceptor.accept(stream).await {
                        Ok(s) => s,
                        Err(_) => return,
                    };
                    if verify_client_allowlist(&tls, &cfg).is_err() {
                        return;
                    }
                    let io = TokioIo::new(tls);
                    let svc = service_fn(move |req| {
                        handle_http(req, verifier.clone(), processor.clone(), cfg.max_body_bytes)
                    });
                    let _ = http1::Builder::new().serve_connection(io, svc).await;
                });
            }
        });
    });
    Ok(())
}

fn handle_unix_stream(
    mut stream: UnixStream,
    verifier: Arc<dyn EnvelopeVerifier + Send + Sync>,
    processor: Arc<dyn ControlProcessor + Send + Sync>,
    max_bytes: u64,
) -> Result<(), String> {
    let mut buf = Vec::new();
    stream
        .read_to_end(&mut buf)
        .map_err(|e| format!("read unix stream: {e}"))?;
    if buf.len() as u64 > max_bytes {
        return Err("request too large".to_string());
    }
    let input = String::from_utf8(buf).map_err(|_| "invalid utf8".to_string())?;
    let env = parse_and_verify_with(verifier.as_ref(), &input).map_err(|e| format!("{e}"))?;
    processor.handle(env)?;
    write_ok(&stream)?;
    Ok(())
}

fn write_ok(mut stream: &UnixStream) -> Result<(), String> {
    stream
        .write_all(b"{\"ok\":true}\n")
        .map_err(|e| format!("write: {e}"))?;
    Ok(())
}

fn write_error(mut stream: &UnixStream, msg: &str) -> Result<(), String> {
    let payload = format!("{{\"ok\":false,\"error\":\"{}\"}}\n", msg.replace('"', "'"));
    stream
        .write_all(payload.as_bytes())
        .map_err(|e| format!("write: {e}"))?;
    Ok(())
}

async fn handle_http(
    req: Request<hyper::body::Incoming>,
    verifier: Arc<dyn EnvelopeVerifier + Send + Sync>,
    processor: Arc<dyn ControlProcessor + Send + Sync>,
    max_bytes: u64,
) -> Result<Response<Full<Bytes>>, hyper::Error> {
    if req.method() != Method::POST || req.uri().path() != "/control/envelope" {
        return Ok(Response::builder()
            .status(404)
            .body(Full::new(Bytes::from("not found")))
            .unwrap());
    }
    if let Some(len) = req.headers().get(hyper::header::CONTENT_LENGTH) {
        if let Ok(len) = len.to_str() {
            if let Ok(len) = len.parse::<u64>() {
                if len > max_bytes {
                    return Ok(Response::builder()
                        .status(413)
                        .body(Full::new(Bytes::from("too large")))
                        .unwrap());
                }
            }
        }
    }
    let body = req.into_body().collect().await?.to_bytes();
    if body.len() as u64 > max_bytes {
        return Ok(Response::builder()
            .status(413)
            .body(Full::new(Bytes::from("too large")))
            .unwrap());
    }
    let input = String::from_utf8(body.to_vec()).unwrap_or_default();
    match parse_and_verify_with(verifier.as_ref(), &input) {
        Ok(env) => match processor.handle(env) {
            Ok(()) => Ok(Response::builder()
                .status(200)
                .body(Full::new(Bytes::from("ok")))
                .unwrap()),
            Err(_) => Ok(Response::builder()
                .status(400)
                .body(Full::new(Bytes::from("bad request")))
                .unwrap()),
        },
        Err(_) => Ok(Response::builder()
            .status(400)
            .body(Full::new(Bytes::from("bad request")))
            .unwrap()),
    }
}

fn build_tls_config(cfg: &ControlConfig) -> Result<ServerConfig, String> {
    let certs = load_certs(&cfg.https_cert_path)?;
    let key = load_key(&cfg.https_key_path)?;
    let mut roots = RootCertStore::empty();
    let ca_certs = load_certs(&cfg.https_ca_path)?;
    for c in ca_certs {
        roots.add(c).map_err(|_| "invalid ca cert".to_string())?;
    }
    let verifier = WebPkiClientVerifier::builder(Arc::new(roots))
        .build()
        .map_err(|_| "client verifier".to_string())?;
    let config = ServerConfig::builder()
        .with_client_cert_verifier(verifier)
        .with_single_cert(certs, key)
        .map_err(|_| "server config".to_string())?;
    Ok(config)
}

fn load_certs(path: &str) -> Result<Vec<CertificateDer<'static>>, String> {
    let data = fs::read(path).map_err(|e| format!("read certs: {e}"))?;
    let mut reader = std::io::Cursor::new(data);
    let certs = rustls_pemfile::certs(&mut reader)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "parse certs".to_string())?;
    Ok(certs)
}

fn load_key(path: &str) -> Result<PrivateKeyDer<'static>, String> {
    let data = fs::read(path).map_err(|e| format!("read key: {e}"))?;
    let mut reader = std::io::Cursor::new(data);
    let keys = rustls_pemfile::private_key(&mut reader).map_err(|_| "parse key".to_string())?;
    keys.ok_or_else(|| "missing private key".to_string())
}

fn verify_client_allowlist<S>(
    tls_stream: &tokio_rustls::server::TlsStream<S>,
    cfg: &ControlConfig,
) -> Result<(), String> {
    if cfg.https_client_allowlist.is_empty() {
        return Ok(());
    }
    let (_, session) = tls_stream.get_ref();
    let certs = session
        .peer_certificates()
        .ok_or_else(|| "no client cert".to_string())?;
    let end = certs.first().ok_or_else(|| "no client cert".to_string())?;
    let fingerprint = sha256_hex(end.as_ref());
    if cfg
        .https_client_allowlist
        .iter()
        .any(|f| f.eq_ignore_ascii_case(&fingerprint))
    {
        Ok(())
    } else {
        Err("client cert not allowlisted".to_string())
    }
}

fn sha256_hex(data: &[u8]) -> String {
    let digest = sha2::Sha256::digest(data);
    hex::encode(digest)
}

fn check_peer(stream: &UnixStream, cfg: &ControlConfig) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        use libc::{getsockopt, ucred, SOL_SOCKET, SO_PEERCRED};
        let fd = stream.as_raw_fd();
        let mut cred: ucred = unsafe { std::mem::zeroed() };
        let mut len = std::mem::size_of::<ucred>() as libc::socklen_t;
        let rc = unsafe {
            getsockopt(
                fd,
                SOL_SOCKET,
                SO_PEERCRED,
                &mut cred as *mut _ as *mut _,
                &mut len,
            )
        };
        if rc != 0 {
            return Err("getsockopt failed".to_string());
        }
        let uid = cred.uid as u32;
        let gid = cred.gid as u32;
        let allowed_uid = uid == 0 || cfg.unix_allowed_uids.contains(&uid);
        let allowed_gid =
            gid == unsafe { libc::getgid() } as u32 || cfg.unix_allowed_gids.contains(&gid);
        if allowed_uid || allowed_gid {
            Ok(())
        } else {
            Err("peer not authorized".to_string())
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = stream;
        let _ = cfg;
        Ok(())
    }
}
