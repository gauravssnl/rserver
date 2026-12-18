use std::convert::TryFrom;
use std::sync::Arc;

use rcgen::{
    BasicConstraints, Certificate, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa,
    KeyPair, KeyUsagePurpose,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::{ClientConfig, RootCertStore, ServerConfig};

/// HTTPS interception material: a local CA that signs per-host certificates
/// presented to clients, plus a rustls client config for the real upstream.
pub struct TlsMaterials {
    pub ca_key: KeyPair,
    pub ca_cert: Certificate,
    pub ca_cert_pem: String,
    pub connector_config: Arc<ClientConfig>,
}

impl TlsMaterials {
    pub fn new() -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        // Generate an in-memory CA dedicated to this server instance.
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
        let ca_cert_pem = ca_cert.pem();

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
            ca_cert_pem,
            connector_config: Arc::new(client_config),
        })
    }

    /// Build a server config with a leaf certificate for `host`, signed by the local CA.
    pub fn server_config_for(
        &self,
        host: &str,
    ) -> Result<Arc<ServerConfig>, Box<dyn std::error::Error + Send + Sync>> {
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

    pub fn server_name(
        host: &str,
    ) -> Result<ServerName<'static>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(ServerName::try_from(host.to_string())?)
    }

    pub fn write_ca_cert(&self, path: &str) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        std::fs::write(path, self.ca_cert_pem.as_bytes())?;
        Ok(())
    }
}
