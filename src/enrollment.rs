use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair};
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

pub struct EnrollmentOutput {
    pub key_path: String,
    pub csr_path: String,
}

pub fn generate_csr(agent_id: &str, out_dir: &str) -> Result<EnrollmentOutput, String> {
    if !Path::new(out_dir).exists() {
        fs::create_dir_all(out_dir).map_err(|e| format!("mkdir enroll: {e}"))?;
        #[cfg(unix)]
        {
            let _ = fs::set_permissions(out_dir, fs::Permissions::from_mode(0o700));
        }
    }

    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, agent_id);

    let mut params = CertificateParams::default();
    params.distinguished_name = dn;
    let key_pair = KeyPair::generate().map_err(|e| format!("key gen: {e}"))?;

    let csr = params
        .serialize_request(&key_pair)
        .map_err(|e| format!("csr: {e}"))?;
    let key_pem = key_pair.serialize_pem();

    let key_path = format!("{}/agent.key", out_dir);
    let csr_path = format!("{}/agent.csr", out_dir);
    fs::write(&key_path, key_pem).map_err(|e| format!("write key: {e}"))?;
    fs::write(&csr_path, csr.der()).map_err(|e| format!("write csr: {e}"))?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600));
        let _ = fs::set_permissions(&csr_path, fs::Permissions::from_mode(0o600));
    }
    Ok(EnrollmentOutput { key_path, csr_path })
}
