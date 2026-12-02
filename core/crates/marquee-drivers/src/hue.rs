//! Hue Entertainment driver.
//!
//! One Marquee device = one entertainment configuration ("area"); each
//! channel is a cell (`Segments { n }`). `device.config`:
//! `{ "bridge": "192.168.1.2", "application_id": "...", "clientkey": "<hex>",
//!    "config_id": "<uuid>" }` — obtained by the pairing flow (link button).
//!
//! Lamps ignore REST while streaming, so `close` stops the stream to hand
//! the area back.

use marquee_model::Device;
use marquee_sched::OutputCommand;

use crate::proto::huestream;
use crate::stream::cells_of;
use crate::{Driver, DriverError, Result};

pub struct HueEntertainmentDriver {
    #[cfg(feature = "hue-dtls")]
    sessions: std::collections::HashMap<String, dtls::Session>,
    seq: u8,
}

impl Default for HueEntertainmentDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl HueEntertainmentDriver {
    pub fn new() -> Self {
        Self {
            #[cfg(feature = "hue-dtls")]
            sessions: Default::default(),
            seq: 0,
        }
    }
}

pub(crate) fn cfg<'a>(d: &'a Device, key: &str) -> Result<&'a str> {
    d.config
        .get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| DriverError::Config(format!("{}: missing config.{key}", d.id)))
}

impl Driver for HueEntertainmentDriver {
    fn name(&self) -> &'static str {
        "hue-entertainment"
    }

    #[cfg(feature = "hue-dtls")]
    fn open(&mut self, d: &Device) -> Result<()> {
        let s = dtls::Session::start(
            cfg(d, "bridge")?,
            cfg(d, "application_id")?,
            cfg(d, "clientkey")?,
            cfg(d, "config_id")?,
        )?;
        self.sessions.insert(d.id.clone(), s);
        Ok(())
    }

    #[cfg(not(feature = "hue-dtls"))]
    fn open(&mut self, _d: &Device) -> Result<()> {
        Err(DriverError::Unsupported("built without hue-dtls".into()))
    }

    fn apply(&mut self, d: &Device, cmd: &OutputCommand) -> Result<()> {
        let cells = cells_of(d, cmd);
        let channels: Vec<(u8, marquee_model::Rgb)> = cells
            .iter()
            .enumerate()
            .map(|(i, c)| (i as u8, *c))
            .collect();
        self.seq = self.seq.wrapping_add(1);
        let msg = huestream::message(cfg(d, "config_id")?, self.seq, &channels);
        #[cfg(feature = "hue-dtls")]
        {
            if !self.sessions.contains_key(&d.id) {
                self.open(d)?;
            }
            self.sessions.get_mut(&d.id).unwrap().send(&msg)
        }
        #[cfg(not(feature = "hue-dtls"))]
        {
            let _ = msg;
            Err(DriverError::Unsupported("built without hue-dtls".into()))
        }
    }

    fn close(&mut self, d: &Device) -> Result<()> {
        #[cfg(feature = "hue-dtls")]
        if let Some(s) = self.sessions.remove(&d.id) {
            s.stop()?;
        }
        let _ = d;
        Ok(())
    }
}

#[cfg(feature = "hue-dtls")]
pub mod dtls {
    //! DTLS 1.2 PSK transport + minimal CLIP v2 HTTPS calls.

    use std::io::{Read, Write};
    use std::net::{TcpStream, UdpSocket};
    use std::time::Duration;

    use openssl::ssl::{SslConnector, SslMethod, SslStream, SslVerifyMode};

    use crate::{DriverError, Result};

    fn ssl_err(e: impl std::fmt::Display) -> DriverError {
        DriverError::Protocol(e.to_string())
    }

    /// Connected UDP socket presented as a stream for OpenSSL's DTLS.
    #[derive(Debug)]
    pub struct UdpStream(UdpSocket);

    impl Read for UdpStream {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.recv(buf)
        }
    }
    impl Write for UdpStream {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.send(buf)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Minimal HTTPS request to the bridge. Bridges use a self-signed
    /// certificate issued by the Hue CA; this skips verification on the LAN.
    // TODO(phase-1): pin the Signify root CA instead of disabling verification.
    pub fn https(
        bridge: &str,
        method: &str,
        path: &str,
        app_key: &str,
        body: &str,
    ) -> Result<String> {
        let mut b = SslConnector::builder(SslMethod::tls()).map_err(ssl_err)?;
        b.set_verify(SslVerifyMode::NONE);
        let conn = b.build();
        let tcp = TcpStream::connect((bridge, 443))?;
        tcp.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut s = conn
            .configure()
            .map_err(ssl_err)?
            .verify_hostname(false)
            .connect(bridge, tcp)
            .map_err(ssl_err)?;
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {bridge}\r\nhue-application-key: {app_key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        s.write_all(req.as_bytes())?;
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        Ok(out)
    }

    pub struct Session {
        stream: SslStream<UdpStream>,
        bridge: String,
        app_id: String,
        config_id: String,
    }

    impl Session {
        pub fn start(
            bridge: &str,
            app_id: &str,
            clientkey_hex: &str,
            config_id: &str,
        ) -> Result<Self> {
            let path = format!("/clip/v2/resource/entertainment_configuration/{config_id}");
            https(bridge, "PUT", &path, app_id, r#"{"action":"start"}"#)?;

            let key: Vec<u8> = (0..clientkey_hex.len())
                .step_by(2)
                .filter_map(|i| {
                    clientkey_hex
                        .get(i..i + 2)
                        .and_then(|h| u8::from_str_radix(h, 16).ok())
                })
                .collect();
            let identity = app_id.to_string();
            let mut b = SslConnector::builder(SslMethod::dtls()).map_err(ssl_err)?;
            b.set_cipher_list("PSK-AES128-GCM-SHA256")
                .map_err(ssl_err)?;
            b.set_verify(SslVerifyMode::NONE);
            b.set_psk_client_callback(move |_ssl, _hint, id_buf, psk_buf| {
                let id = identity.as_bytes();
                if id.len() + 1 > id_buf.len() || key.len() > psk_buf.len() {
                    return Ok(0);
                }
                id_buf[..id.len()].copy_from_slice(id);
                id_buf[id.len()] = 0;
                psk_buf[..key.len()].copy_from_slice(&key);
                Ok(key.len())
            });
            let conn = b.build();
            let sock = UdpSocket::bind("0.0.0.0:0")?;
            sock.connect((bridge, super::huestream::PORT))?;
            sock.set_read_timeout(Some(Duration::from_secs(3)))?;
            let mut cfg = conn.configure().map_err(ssl_err)?;
            cfg.set_use_server_name_indication(false);
            cfg.set_verify_hostname(false);
            let stream = cfg.connect(bridge, UdpStream(sock)).map_err(ssl_err)?;
            Ok(Self {
                stream,
                bridge: bridge.into(),
                app_id: app_id.into(),
                config_id: config_id.into(),
            })
        }

        pub fn send(&mut self, msg: &[u8]) -> Result<()> {
            self.stream.ssl_write(msg).map_err(ssl_err)?;
            Ok(())
        }

        pub fn stop(mut self) -> Result<()> {
            let _ = self.stream.shutdown();
            let path = format!(
                "/clip/v2/resource/entertainment_configuration/{}",
                self.config_id
            );
            https(
                &self.bridge,
                "PUT",
                &path,
                &self.app_id,
                r#"{"action":"stop"}"#,
            )?;
            Ok(())
        }
    }
}
