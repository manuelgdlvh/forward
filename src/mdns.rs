use std::{
    error::Error,
    io,
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use mdns_sd::{ServiceDaemon, ServiceInfo};

/// Keeps the configured names published until dropped.
pub struct Advertisement {
    daemon: ServiceDaemon,
}

/// Publishes HTTP names using the address and port of an already bound listener.
pub fn advertise(
    hosts: &[String],
    bind: SocketAddr,
) -> Result<Option<Advertisement>, Box<dyn Error + Send + Sync>> {
    if hosts.is_empty() || bind.ip().is_loopback() {
        return Ok(None);
    }
    if bind.port() == 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "mDNS needs a bound port").into());
    }

    let addresses: Vec<_> = if bind.ip().is_unspecified() {
        if_addrs::get_if_addrs()?
            .into_iter()
            .filter(|interface| interface.is_oper_up() && !interface.is_loopback())
            .map(|interface| interface.ip())
            .filter(|ip| ip.is_ipv4() == bind.is_ipv4())
            .collect()
    } else {
        vec![bind.ip()]
    };
    if addresses.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::AddrNotAvailable,
            "no LAN address to publish via mDNS",
        )
        .into());
    }

    let services = hosts
        .iter()
        .map(|host| service_info(host, &addresses, bind.port()))
        .collect::<Result<Vec<_>, _>>()?;
    let advertisement = Advertisement {
        daemon: ServiceDaemon::new()?,
    };
    for service in services {
        advertisement.daemon.register(service)?;
    }
    Ok(Some(advertisement))
}

impl Drop for Advertisement {
    fn drop(&mut self) {
        if let Ok(status) = self.daemon.shutdown() {
            let _ = status.recv_timeout(Duration::from_secs(1));
        }
    }
}

fn service_info(host: &str, addresses: &[IpAddr], port: u16) -> mdns_sd::Result<ServiceInfo> {
    let name = host.to_ascii_lowercase();
    let name = name.strip_suffix('.').unwrap_or(&name);
    let label = name.strip_suffix(".local").unwrap_or(name);
    if label.is_empty()
        || label.len() > 63
        || label.starts_with('-')
        || label.ends_with('-')
        || !label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err(mdns_sd::Error::Msg(format!(
            "invalid mDNS hostname {host:?}"
        )));
    }

    ServiceInfo::new(
        "_http._tcp.local.",
        label,
        &format!("{label}.local."),
        addresses,
        port,
        &[] as &[(&str, &str)],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_http_service_for_each_local_name() {
        let ip = "192.0.2.10".parse().unwrap();
        for (host, expected) in [("API.local.", "api.local."), ("staging", "staging.local.")] {
            let service = service_info(host, &[ip], 8080).unwrap();
            assert_eq!(service.get_hostname(), expected);
            assert_eq!(service.get_port(), 8080);
            assert!(service.get_addresses().contains(&ip));
        }
        assert!(service_info("external.example", &[ip], 8080).is_err());
    }
}
