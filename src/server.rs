use std::sync::Arc;

use futures::future::poll_fn;
use tokio::{
    io::{self, AsyncRead, AsyncReadExt, AsyncWriteExt, Interest},
    net::{TcpListener, TcpStream},
};
use tokio_rustls::{TlsAcceptor, TlsConnector};

use crate::{
    config::Config,
    tls::{install_ca_cert, CaInstallResult, TlsMaterials},
    Request,
};

/// RServer's Server struct.
pub struct Server {
    pub config: Config,
}

impl Server {
    pub fn new(config: Config) -> Self {
        Self { config }
    }
    /// Start server at the given host and port which will handle requests recieved from clients/apps.
    ///
    /// Example
    /// ```no_run
    /// use rserver::Config;
    /// use rserver::Server;
    ///
    /// #[tokio::main]
    /// async fn main() -> Result<(), Box<dyn std::error::Error>> {
    ///     let config = Config::default();
    ///     let server = Server::new(config);
    ///     server.start().await
    /// }
    /// ```
    pub async fn start(self) -> Result<(), Box<dyn std::error::Error>> {
        let address = format!("{}:{}", self.config.host, self.config.port);
        let listener = TcpListener::bind(address.clone()).await?;
        println!("Serving on {}", address);

        let tls = if self.config.decipher_https {
            let tls = match TlsMaterials::load_or_create(
                &self.config.ca_cert_path,
                &self.config.ca_key_path,
            ) {
                Ok(tls) => Arc::new(tls),
                Err(e) => {
                    return Err(
                        std::io::Error::new(std::io::ErrorKind::Other, e.to_string()).into(),
                    )
                }
            };
            if tls.ca_loaded_from_disk {
                println!(
                    "HTTPS deciphering enabled. Loaded existing CA certificate from {} (key: {})",
                    self.config.ca_cert_path, self.config.ca_key_path
                );
            } else {
                println!(
                    "HTTPS deciphering enabled. Generated persistent CA certificate {} (key: {})",
                    self.config.ca_cert_path, self.config.ca_key_path
                );
            }
            if self.config.install_ca {
                let cert_pem = std::fs::read_to_string(&self.config.ca_cert_path)
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))?;
                match install_ca_cert(&cert_pem, &self.config.ca_bundle_path) {
                    Ok(CaInstallResult::Installed) => println!(
                        "Installed local CA into system CA bundle {} (backup at {}.rserver.bak)",
                        self.config.ca_bundle_path, self.config.ca_bundle_path
                    ),
                    Ok(CaInstallResult::AlreadyInstalled) => println!(
                        "Local CA is already present in system CA bundle {}",
                        self.config.ca_bundle_path
                    ),
                    Err(e) => eprintln!(
                        "Could not install local CA into {}: {}. Clients must trust {} manually.",
                        self.config.ca_bundle_path, e, self.config.ca_cert_path
                    ),
                }
            }
            Some(tls)
        } else {
            None
        };

        loop {
            let mut client = listener.accept().await?.0;
            let config = self.config.clone();
            let tls = tls.clone();
            tokio::task::spawn(async move { handle_client(&mut client, config, tls).await });
        }
    }
}

// Handle client TcpStream.
async fn handle_client(
    client: &mut TcpStream,
    config: Config,
    tls: Option<Arc<TlsMaterials>>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let request_buffer = read_stream(client).await?;
    println!(
        "******************* Request Received *****************\n{}\n",
        String::from_utf8_lossy(&request_buffer).trim()
    );
    let request = Request::from(request_buffer);
    // println!("request: {:?}", request);
    connect_and_handle_client_request(client, request, &config, tls.as_deref()).await?;
    Ok(())
}

/// Read data from a TcpStream. Data is returned as Vec<u8> (bytes).
pub async fn read_stream(
    stream: &mut TcpStream,
) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
    let mut buffer: Vec<u8> = Vec::new();
    let ready = stream.ready(Interest::READABLE).await?;
    if ready.is_readable() {
        let buffer_size: usize = 1024;
        loop {
            let mut fixed_buffer = vec![0; buffer_size];
            match stream.read(&mut fixed_buffer).await {
                Ok(n) if n == 0 => break,
                Ok(n) if n < buffer_size => {
                    buffer.append(&mut fixed_buffer[..n].to_vec());
                    break;
                }
                Ok(_) => {
                    buffer.append(&mut fixed_buffer);
                }
                Err(e) => {
                    println!("Error in reading stram data: {}", e);
                    break;
                }
            }
        }
    }
    Ok(buffer)
}

/// Return true when `buffer` contains a complete HTTP message (headers + body).
fn http_message_complete(buffer: &[u8]) -> bool {
    let separator = b"\r\n\r\n";
    let header_end = match buffer.windows(4).position(|w| w == separator) {
        Some(pos) => pos + 4,
        None => return false,
    };
    let headers = String::from_utf8_lossy(&buffer[..header_end]);
    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    for line in headers.lines() {
        if let Some((key, value)) = line.split_once(':') {
            if key.eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().ok();
            } else if key.eq_ignore_ascii_case("transfer-encoding")
                && value.trim().eq_ignore_ascii_case("chunked")
            {
                chunked = true;
            }
        }
    }
    if chunked {
        return buffer.windows(5).any(|w| w == b"0\r\n\r\n");
    }
    match content_length {
        Some(len) => buffer.len() >= header_end + len,
        None => true,
    }
}

/// Read exactly one HTTP message from an already-established TLS stream.
async fn read_tls_stream<S>(
    stream: &mut S,
) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>>
where
    S: AsyncRead + Unpin,
{
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8096];
    loop {
        let read = tokio::time::timeout(std::time::Duration::from_secs(15), stream.read(&mut chunk))
            .await;
        match read {
            Ok(Ok(0)) => break,
            Ok(Ok(n)) => {
                buffer.extend_from_slice(&chunk[..n]);
                if http_message_complete(&buffer) {
                    break;
                }
            }
            Ok(Err(e)) => return Err(Box::new(e)),
            Err(_) => {
                println!("Timeout while reading deciphered HTTP message");
                break;
            }
        }
    }
    Ok(buffer)
}

/// Connect to remote address or proxy & handle client request.
async fn connect_and_handle_client_request(
    client: &mut TcpStream,
    request: Request,
    config: &Config,
    tls: Option<&TlsMaterials>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    println!("Handling client request....");
    let address = if config.enable_proxy {
        format!("{}:{}", config.proxy_host, config.proxy_port)
    } else {
        format!("{}:{}", request.host, request.port)
    };
    println!("Connecting to the remote host ({})", address);
    let mut remote = TcpStream::connect(address.clone()).await?;
    println!("Connected to the remote host ({})", address);

    match (request.method.as_str(), tls) {
        ("CONNECT", Some(tls)) if !config.enable_proxy => {
            handle_connect_deciphered(client, request, remote, tls).await?;
        }
        ("CONNECT", _) => handle_connect(client, request, &mut remote).await?,
        _ => handle_default(client, request, &mut remote).await?,
    }

    println!("******** Complete Response sent to the client ********\n");

    Ok(())
}

/// Handle requests which are not CONNECT, i.e. GET, POST, etc.
async fn handle_default(
    client: &mut TcpStream,
    request: Request,
    remote: &mut TcpStream,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    println!("Handling non-HTTPS request....");
    match remote.write(&request.raw_data).await {
        Ok(n) => println!(
            "Wrote {} bytes and data to remote: {:?}",
            n,
            String::from_utf8_lossy(&request.raw_data)
        ),
        Err(e) => println!("Write error in remote: {}", e),
    }
    match read_stream(remote).await {
        Ok(response) => {
            println!(
                "Read {} bytes and data from server: {:?}",
                response.len(),
                String::from_utf8_lossy(&response)
            );
            match client.write(&response).await {
                Ok(n) => println!(
                    "Wrote {} bytes and data to client: {:?}",
                    n,
                    String::from_utf8_lossy(&response)
                ),
                Err(e) => println!("Write error in client: {}", e),
            }
        }
        Err(e) => println!("Write error in client: {}", e),
    }
    Ok(())
}

/// Terminate TLS from the client with a locally signed certificate, read the
/// deciphered HTTP request, forward it over a real TLS connection to the
/// destination, and log the deciphered HTTP response.
async fn handle_connect_deciphered(
    client: &mut TcpStream,
    request: Request,
    remote: TcpStream,
    tls: &TlsMaterials,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    println!("Handling HTTPS request (deciphering enabled)....");

    let empty_response = format!("{} 200 Connection Established\r\n\r\n", request.version);
    println!(
        "********** Sending Response to client **********\n{}",
        empty_response.trim()
    );
    client.write_all(empty_response.as_bytes()).await?;

    let server_config = tls.server_config_for(&request.host)?;
    let acceptor = TlsAcceptor::from(server_config);
    let mut client_tls = acceptor.accept(client).await?;

    let server_name = TlsMaterials::server_name(&request.host)?;
    let connector = TlsConnector::from(tls.connector_config.clone());
    let mut remote_tls = connector.connect(server_name, remote).await?;

    // Read the TLS-encrypted client request as plaintext HTTP.
    let deciphered_request = read_tls_stream(&mut client_tls).await?;
    println!(
        "******************* Deciphered HTTPS Request *****************\n{}\n",
        String::from_utf8_lossy(&deciphered_request).trim()
    );
    remote_tls.write_all(&deciphered_request).await?;

    // Read the TLS-encrypted upstream response as plaintext HTTP and send it
    // back inside the client's TLS tunnel.
    let deciphered_response = read_tls_stream(&mut remote_tls).await?;
    println!(
        "******************* Deciphered HTTPS Response *****************\n{}\n",
        String::from_utf8_lossy(&deciphered_response).trim()
    );
    client_tls.write_all(&deciphered_response).await?;
    client_tls.shutdown().await?;
    remote_tls.shutdown().await?;

    Ok(())
}

/// Handles CONNECT method request between client & remote TcpStream.
/// Send 200 Connection Established Response first and then copy the data between
/// those strams bi-directionally.
async fn handle_connect(
    client: &mut TcpStream,
    request: Request,
    remote: &mut TcpStream,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    println!("Handling HTTPS request....");
    let empty_response = format!("{} 200 Connection Established\r\n\r\n", request.version);
    println!(
        "********** Sending Response to client **********\n{}",
        empty_response.trim()
    );
    client.write_all(empty_response.as_bytes()).await?;

    let (mut cr, mut cw) = client.split();
    let (mut rr, mut rw) = remote.split();

    let client_to_remote = async {
        let mut buffer = vec![0; 8096];
        let mut read_half = tokio::io::ReadBuf::new(&mut buffer);
        let _peeked_data_len = poll_fn(|cx| cr.poll_peek(cx, &mut read_half)).await?;
        io::copy(&mut cr, &mut rw).await?;
        rw.shutdown().await
    };

    let remote_to_client = async {
        let mut buffer = vec![0; 8096];
        let mut read_half = tokio::io::ReadBuf::new(&mut buffer);
        let _peeked_data_len = poll_fn(|cx| rr.poll_peek(cx, &mut read_half)).await?;
        io::copy(&mut rr, &mut cw).await?;
        cw.shutdown().await
    };

    tokio::try_join!(client_to_remote, remote_to_client)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::http_message_complete;

    #[test]
    fn detects_complete_request() {
        let request = b"GET / HTTP/1.1\r\nHost: opencode.ai\r\n\r\n";
        assert!(http_message_complete(request));
    }

    #[test]
    fn detects_content_length_body() {
        let mut response = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello".to_vec();
        assert!(http_message_complete(&response));
        response.pop();
        assert!(!http_message_complete(&response));
    }

    #[test]
    fn detects_chunked_body() {
        let response = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n";
        assert!(http_message_complete(response));
        assert!(!http_message_complete(&response[..response.len() - 5]));
    }

    #[test]
    fn incomplete_headers() {
        assert!(!http_message_complete(b"GET / HTTP/1.1\r\nHost: opencode.ai\r\n"));
    }
}
