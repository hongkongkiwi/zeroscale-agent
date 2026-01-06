use reqwest::{Certificate, Identity};
use std::fs;

pub fn build_mtls_client(
    ca_path: &str,
    cert_path: &str,
    key_path: &str,
) -> Result<reqwest::Client, String> {
    let cert_pem = fs::read(cert_path).map_err(|e| format!("read client cert: {e}"))?;
    let key_pem = fs::read(key_path).map_err(|e| format!("read client key: {e}"))?;
    let mut id_pem = Vec::new();
    id_pem.extend_from_slice(&cert_pem);
    if !id_pem.ends_with(b"\n") {
        id_pem.push(b'\n');
    }
    id_pem.extend_from_slice(&key_pem);
    let identity = Identity::from_pem(&id_pem).map_err(|e| format!("identity: {e}"))?;

    let ca_pem = fs::read(ca_path).map_err(|e| format!("read ca: {e}"))?;
    let ca = Certificate::from_pem(&ca_pem).map_err(|e| format!("ca cert: {e}"))?;

    reqwest::Client::builder()
        .use_rustls_tls()
        .identity(identity)
        .add_root_certificate(ca)
        .build()
        .map_err(|e| format!("build client: {e}"))
}
