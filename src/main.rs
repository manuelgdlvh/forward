pub mod config;
pub mod mdns;
pub mod protocol;
pub mod router;
pub mod rule;

use std::{env, error::Error, io, net::SocketAddr, path::PathBuf, time::Duration};

use futures_util::{StreamExt, stream::FuturesUnordered};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::sleep,
};

use crate::{config::Config, protocol::Protocol, router::Router};

const MAX_ROUTING_BYTES: u64 = 64 * 1024;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    tracing_subscriber::fmt()
        .with_writer(io::stderr)
        .try_init()?;

    let path = env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from("config.toml"), PathBuf::from);
    let config = Config::load(&path)
        .map_err(|error| io::Error::other(format!("could not load {}: {error}", path.display())))?;
    run(&config).await
}

async fn run(config: &Config) -> Result<(), Box<dyn Error + Send + Sync>> {
    let router = Router::new(config.sets());
    let listener = TcpListener::bind(config.bind_addr()?).await?;
    let address = listener.local_addr()?;
    tracing::info!(%address, "Listening");
    let _advertisement = match mdns::advertise(config.mdns(), address) {
        Ok(advertisement) => {
            if advertisement.is_some() {
                tracing::info!(hosts = ?config.mdns(), "mDNS names registered");
            }
            advertisement
        }
        Err(error) => {
            tracing::warn!(%error, "Could not start mDNS");
            None
        }
    };

    tokio::select! {
        result = serve(&listener, &router) => result?,
        Ok(()) = tokio::signal::ctrl_c() => {},
    }
    Ok(())
}

async fn serve(listener: &TcpListener, router: &Router<'_>) -> io::Result<()> {
    let mut connections = FuturesUnordered::new();
    loop {
        tokio::select! {
            accepted = accept_connection(listener) => {
                let (stream, peer) = accepted?;
                connections.push(async move {
                    if let Err(error) = forward_connection(stream, router).await {
                        tracing::warn!(%peer, %error, "Connection ended with an error");
                    }
                });
            }
            _ = connections.next(), if !connections.is_empty() => {}
        }
    }
}

async fn accept_connection(listener: &TcpListener) -> io::Result<(TcpStream, SocketAddr)> {
    loop {
        match listener.accept().await {
            Ok(connection) => return Ok(connection),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::InvalidInput
                        | io::ErrorKind::NotConnected
                        | io::ErrorKind::Unsupported
                ) || listener.local_addr().is_err() =>
            {
                return Err(error);
            }
            Err(error) => {
                tracing::warn!(%error, "Could not accept connection");
                sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

async fn forward_connection(mut incoming: TcpStream, router: &Router<'_>) -> io::Result<()> {
    let mut initial_bytes = Vec::new();
    let mut reader = (&mut incoming).take(MAX_ROUTING_BYTES);
    let target = loop {
        if reader.read_buf(&mut initial_bytes).await? == 0 {
            return Ok(());
        }
        match Protocol::try_from(initial_bytes.as_slice()) {
            Ok(protocol) => break router.resolve(&protocol),
            Err(error) if error.is_incomplete() && reader.limit() > 0 => continue,
            Err(error) => return Err(io::Error::new(io::ErrorKind::InvalidData, error)),
        }
    };
    let Some(target) = target else { return Ok(()) };

    let mut outgoing = TcpStream::connect(target).await?;
    outgoing.write_all(&initial_bytes).await?;
    tokio::io::copy_bidirectional(&mut incoming, &mut outgoing).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::timeout;

    #[tokio::test(flavor = "current_thread")]
    async fn forwards_split_request_and_reply_while_another_client_is_idle() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let backend = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let router = Router::new(vec![rule::Set::new(
            backend.local_addr().unwrap(),
            vec![rule::Rule::Hostname(rule::hostname::Rule::Equals(
                "api.local",
            ))],
        )]);

        let exchange = async {
            let address = listener.local_addr().unwrap();
            let _idle = TcpStream::connect(address).await.unwrap();
            let mut malformed = TcpStream::connect(address).await.unwrap();
            malformed.write_all(b"invalid\r\n\r\n").await.unwrap();
            assert_eq!(malformed.read(&mut [0]).await.unwrap(), 0);

            let request_start = b"POST / HTTP/1.1\r\nHost: api.local\r\nContent-Length: 4\r\n\r";
            let request_end = b"\nbody";
            let response = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nOK";

            let client = async {
                let mut stream = TcpStream::connect(address).await.unwrap();
                stream.write_all(request_start).await.unwrap();
                tokio::task::yield_now().await;
                stream.write_all(request_end).await.unwrap();
                stream.shutdown().await.unwrap();
                let mut received = Vec::new();
                stream.read_to_end(&mut received).await.unwrap();
                assert_eq!(received, response);
            };
            let upstream = async {
                let (mut stream, _) = backend.accept().await.unwrap();
                let mut received = Vec::new();
                stream.read_to_end(&mut received).await.unwrap();
                assert_eq!(&received[..request_start.len()], request_start);
                assert_eq!(&received[request_start.len()..], request_end);
                stream.write_all(response).await.unwrap();
            };
            tokio::join!(client, upstream);

            let mut unmatched = TcpStream::connect(address).await.unwrap();
            unmatched
                .write_all(b"GET / HTTP/1.1\r\nHost: other.local\r\n\r\n")
                .await
                .unwrap();
            assert_eq!(unmatched.read(&mut [0]).await.unwrap(), 0);
        };

        tokio::select! {
            result = serve(&listener, &router) => panic!("forwarding stopped: {result:?}"),
            result = timeout(Duration::from_secs(5), exchange) => result.unwrap(),
        }
    }
}
