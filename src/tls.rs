use std::convert::TryFrom;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use rcgen::{
    BasicConstraints, Certificate, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa,
    KeyPair, KeyUsagePurpose,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::{ClientConfig, RootCertStore, ServerConfig};

type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// HTTPS interception material: a CA that signs per-host certificates
/// presented to clients, plus a rustls client config for the real upstream.
pub struct TlsMaterials {
    pub ca_key: KeyPair,
    pub ca_cert: Certificate,
    pub ca_loaded_from_disk: bool,
    pub connector_config: Arc<ClientConfig>,
}

impl TlsMaterials {
    /// Load an existing CA from `cert_path`/`key_path`, or generate and persist
    /// a new pair when neither file exists. Keeping the same CA across restarts
    /// means clients only need to trust it once.
    pub fn load_or_create(cert_path: &str, key_path: &str) -> Result<Self, BoxError> {
        let cert_exists = Path::new(cert_path).exists();
        let key_exists = Path::new(key_path).exists();

        let (ca_key, ca_cert, ca_loaded_from_disk) = match (cert_exists, key_exists) {
            (true, true) => {
                let cert_pem = std::fs::read_to_string(cert_path)?;
                let key_pem = std::fs::read_to_string(key_path)?;
                let ca_key = KeyPair::from_pem(&key_pem)?;
                let ca_params = CertificateParams::from_ca_cert_pem(&cert_pem)?;
                if !matches!(ca_params.is_ca, IsCa::Ca(_)) {
                    return Err("CA certificate does not have CA basic constraints".into());
                }
                // Reconstruct rcgen's `Certificate` view from the stored CA
                // params and key. The original PEM is preserved for clients.
                let ca_cert = ca_params.self_signed(&ca_key)?;
                (ca_key, ca_cert, true)
            }
            (false, false) => {
                let (ca_key, ca_cert) = Self::generate_ca()?;
                write_pem(cert_path, &ca_cert.pem(), 0o644)?;
                write_pem(key_path, &ca_key.serialize_pem(), 0o600)?;
                (ca_key, ca_cert, false)
            }
            (true, false) => {
                return Err(format!(
                    "CA certificate '{}' exists but its private key '{}' is missing",
                    cert_path, key_path
                )
                .into())
            }
            (false, true) => {
                return Err(format!(
                    "CA private key '{}' exists but its certificate '{}' is missing",
                    key_path, cert_path
                )
                .into())
            }
        };

        let roots = RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };

        let mut client_config = ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
        // Force HTTP/1.1 upstream so intercepted bytes remain readable HTTP.
        client_config.alpn_protocols = vec![b"http/1.1".to_vec()];

        Ok(Self {
            ca_key,
            ca_cert,
            ca_loaded_from_disk,
            connector_config: Arc::new(client_config),
        })
    }

    fn generate_ca() -> Result<(KeyPair, Certificate), BoxError> {
        let mut ca_params = CertificateParams::new(Vec::<String>::new())?;
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca_params
            .distinguished_name
            .push(DnType::CommonName, "RServer Local CA");
        ca_params.key_usages.push(KeyUsagePurpose::DigitalSignature);
        ca_params.key_usages.push(KeyUsagePurpose::KeyCertSign);
        ca_params.key_usages.push(KeyUsagePurpose::CrlSign);
        let ca_key = KeyPair::generate()?;
        let ca_cert = ca_params.self_signed(&ca_key)?;
        Ok((ca_key, ca_cert))
    }

    /// Build a server config with a leaf certificate for `host`, signed by the CA.
    pub fn server_config_for(&self, host: &str) -> Result<Arc<ServerConfig>, BoxError> {
        let mut leaf_params = CertificateParams::new(vec![host.to_string()])?;
        leaf_params
            .distinguished_name
            .push(DnType::CommonName, host);
        leaf_params.use_authority_key_identifier_extension = true;
        leaf_params.key_usages.push(KeyUsagePurpose::DigitalSignature);
        leaf_params
            .extended_key_usages
            .push(ExtendedKeyUsagePurpose::ServerAuth);
        let leaf_key = KeyPair::generate()?;
        let leaf_cert = leaf_params.signed_by(&leaf_key, &self.ca_cert, &self.ca_key)?;
        let mut config = ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(leaf_cert.der().to_vec())],
            PrivateKeyDer::try_from(leaf_key.serialize_der())?,
        )?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Arc::new(config))
    }

    pub fn server_name(host: &str) -> Result<ServerName<'static>, BoxError> {
        Ok(ServerName::try_from(host.to_string())?)
    }
}

/// Result of adding the local CA to a client CA bundle.
#[derive(Debug, PartialEq, Eq)]
pub enum CaInstallResult {
    Installed,
    AlreadyInstalled,
}

/// Append `cert_pem` to `bundle_path` so clients that use this bundle trust the
/// proxy CA without extra command-line flags. A backup of the original bundle
/// is kept at `<bundle_path>.rserver.bak`.
pub fn install_ca_cert(cert_pem: &str, bundle_path: &str) -> Result<CaInstallResult, BoxError> {
    let ca_block = cert_pem.trim();
    let bundle = std::fs::read_to_string(bundle_path)?;
    if bundle.contains(ca_block) {
        return Ok(CaInstallResult::AlreadyInstalled);
    }

    let backup_path = format!("{}.rserver.bak", bundle_path);
    if !Path::new(&backup_path).exists() {
        std::fs::write(&backup_path, bundle.as_bytes())?;
    }

    let mut updated = bundle;
    if !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(ca_block);
    updated.push('\n');
    std::fs::write(bundle_path, updated.as_bytes())?;
    Ok(CaInstallResult::Installed)
}

/// Write PEM data with restrictive permissions for private keys.
fn write_pem(path: &str, contents: &str, mode: u32) -> std::io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }
    #[cfg(not(unix))]
    let _ = mode;
    let mut file = options.open(path)?;
    file.write_all(contents.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::{install_ca_cert, CaInstallResult, TlsMaterials};

    fn temp_paths(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("rserver-ca-test-{}-{}", name, std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        (dir.join("ca.crt"), dir.join("ca.key"))
    }

    #[test]
    fn generates_then_reloads_same_ca() {
        let (cert, key) = temp_paths("reload");
        let _ = std::fs::remove_file(&cert);
        let _ = std::fs::remove_file(&key);

        let first = TlsMaterials::load_or_create(cert.to_str().unwrap(), key.to_str().unwrap()).unwrap();
        assert!(!first.ca_loaded_from_disk);
        assert!(cert.exists());
        assert!(key.exists());
        let first_cert_pem = std::fs::read_to_string(&cert).unwrap();
        let first_key_pem = std::fs::read_to_string(&key).unwrap();

        let second = TlsMaterials::load_or_create(cert.to_str().unwrap(), key.to_str().unwrap()).unwrap();
        assert!(second.ca_loaded_from_disk);
        assert_eq!(first_cert_pem, std::fs::read_to_string(&cert).unwrap());
        assert_eq!(first_key_pem, std::fs::read_to_string(&key).unwrap());

        std::fs::remove_dir_all(cert.parent().unwrap()).unwrap();
    }

    #[test]
    fn errors_when_only_one_ca_file_exists() {
        let (cert, key) = temp_paths("partial");
        let _ = std::fs::remove_file(&cert);
        let _ = std::fs::remove_file(&key);
        std::fs::write(&cert, "cert").unwrap();

        let result = TlsMaterials::load_or_create(cert.to_str().unwrap(), key.to_str().unwrap());
        assert!(result.is_err());

        std::fs::remove_dir_all(cert.parent().unwrap()).unwrap();
    }

    #[test]
    fn installs_ca_into_bundle_once() {
        let dir = std::env::temp_dir().join(format!("rserver-bundle-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bundle = dir.join("ca-bundle.crt");
        std::fs::write(&bundle, "existing-ca\n").unwrap();

        let ca = "-----BEGIN CERTIFICATE-----\nTEST\n-----END CERTIFICATE-----\n";
        assert_eq!(
            install_ca_cert(ca, bundle.to_str().unwrap()).unwrap(),
            CaInstallResult::Installed
        );
        assert_eq!(
            install_ca_cert(ca, bundle.to_str().unwrap()).unwrap(),
            CaInstallResult::AlreadyInstalled
        );
        let contents = std::fs::read_to_string(&bundle).unwrap();
        assert!(contents.starts_with("existing-ca\n"));
        assert!(contents.contains("TEST"));
        assert!(std::path::Path::new(&format!("{}.rserver.bak", bundle.to_str().unwrap())).exists());

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
