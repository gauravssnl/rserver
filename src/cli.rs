use structopt::StructOpt;

#[derive(Debug, StructOpt)]
#[structopt(
    name = "rserver",
    about = "Asynchronous TCP server for intercepting requests, modifying request headers, and replacing responses"
)]
pub struct CliOption {
    /// Server host
    #[structopt(short, long, default_value = "127.0.0.1")]
    pub host: String,

    /// Server port
    #[structopt(short, long, default_value = "8080")]
    pub port: i32,

    /// Enable proxy flag
    #[structopt(long, default_value = "false")]
    pub enable_proxy: String,

    /// Proxy host
    #[structopt(long, required_if("enable-proxy", "true"))]
    pub proxy_host: Option<String>,

    /// Proxy port
    #[structopt(long, required_if("enable-proxy", "true"))]
    pub proxy_port: Option<i32>,

    /// Decipher HTTPS (TLS) traffic using a locally generated CA
    #[structopt(long, default_value = "true")]
    pub decipher_https: String,

    /// Path to the local CA certificate (PEM); loaded if it exists, otherwise generated
    #[structopt(long, default_value = "rserver-ca.crt")]
    pub ca_cert_path: String,

    /// Path to the local CA private key (PEM); loaded if it exists, otherwise generated
    #[structopt(long, default_value = "rserver-ca.key")]
    pub ca_key_path: String,

    /// Append the local CA to the system CA bundle so clients trust it automatically
    #[structopt(long, default_value = "false")]
    pub install_ca: String,

    /// System CA bundle to update when --install-ca is true
    #[structopt(long, default_value = "/etc/ssl/certs/ca-certificates.crt")]
    pub ca_bundle_path: String,
}

impl CliOption {
    pub fn parse() -> Self {
        Self::from_args()
    }
}
