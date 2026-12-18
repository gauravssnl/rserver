use crate::CliOption;

/// RServer's Config struct.
#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: i32,
    pub enable_proxy: bool,
    pub proxy_host: String,
    pub proxy_port: i32,
    pub decipher_https: bool,
    pub ca_cert_path: String,
    pub ca_key_path: String,
    pub install_ca: bool,
    pub ca_bundle_path: String,
}

impl Config {
    pub fn new(
        host: String,
        port: i32,
        enable_proxy: bool,
        proxy_host: String,
        proxy_port: i32,
        decipher_https: bool,
        ca_cert_path: String,
        ca_key_path: String,
        install_ca: bool,
        ca_bundle_path: String,
    ) -> Self {
        Config {
            host,
            port,
            enable_proxy,
            proxy_host,
            proxy_port,
            decipher_https,
            ca_cert_path,
            ca_key_path,
            install_ca,
            ca_bundle_path,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            host: String::from("127.0.0.1"),
            port: 8080,
            enable_proxy: false,
            proxy_host: String::default(),
            proxy_port: i32::default(),
            decipher_https: true,
            ca_cert_path: String::from("rserver-ca.crt"),
            ca_key_path: String::from("rserver-ca.key"),
            install_ca: false,
            ca_bundle_path: String::from("/etc/ssl/certs/ca-certificates.crt"),
        }
    }
}

impl From<CliOption> for Config {
    fn from(cli_option: CliOption) -> Self {
        Self {
            host: cli_option.host,
            port: cli_option.port,
            enable_proxy: matches!(cli_option.enable_proxy.as_str(), "true"),
            proxy_host: match cli_option.proxy_host {
                Some(p) => p,
                _ => String::default(),
            },
            proxy_port: match cli_option.proxy_port {
                Some(p) => p,
                _ => i32::default(),
            },
            decipher_https: matches!(cli_option.decipher_https.as_str(), "true"),
            ca_cert_path: cli_option.ca_cert_path,
            ca_key_path: cli_option.ca_key_path,
            install_ca: matches!(cli_option.install_ca.as_str(), "true"),
            ca_bundle_path: cli_option.ca_bundle_path,
        }
    }
}
