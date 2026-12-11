//! opentrack "UDP over network" output: six little-endian f64 per packet —
//! X, Y, Z (cm), yaw, pitch, roll (degrees).

use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};

pub struct UdpOut {
    socket: UdpSocket,
    target: SocketAddr,
    pub sent: u64,
    pub last_error: Option<String>,
}

pub fn packet(v: &[f64; 6]) -> [u8; 48] {
    let mut b = [0u8; 48];
    for (i, x) in v.iter().enumerate() {
        b[i * 8..i * 8 + 8].copy_from_slice(&x.to_le_bytes());
    }
    b
}

impl UdpOut {
    pub fn new(host: &str, port: u16) -> anyhow::Result<UdpOut> {
        let target = (host, port)
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| anyhow::anyhow!("cannot resolve {host}"))?;
        let bind: SocketAddr = if target.is_ipv4() { "0.0.0.0:0".parse()? } else { "[::]:0".parse()? };
        let socket = UdpSocket::bind(bind)?;
        socket.set_nonblocking(true)?;
        Ok(UdpOut { socket, target, sent: 0, last_error: None })
    }

    pub fn send(&mut self, v: &[f64; 6]) {
        match self.socket.send_to(&packet(v), self.target) {
            Ok(_) => {
                self.sent += 1;
                self.last_error = None;
            }
            // nothing listening yet is normal (opentrack not started); keep going
            Err(e) => self.last_error = Some(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_48_byte_packets() {
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = rx.local_addr().unwrap().port();
        let mut out = UdpOut::new("127.0.0.1", port).unwrap();
        let v = [1.5, -2.0, 3.25, 10.0, -20.0, 0.5];
        out.send(&v);
        let mut buf = [0u8; 64];
        rx.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
        let n = rx.recv(&mut buf).unwrap();
        assert_eq!(n, 48);
        for i in 0..6 {
            assert_eq!(f64::from_le_bytes(buf[i * 8..i * 8 + 8].try_into().unwrap()), v[i]);
        }
    }
}
