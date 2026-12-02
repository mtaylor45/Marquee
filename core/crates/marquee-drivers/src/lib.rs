//! Marquee drivers.
//!
//! Packet builders live in [`proto`] as pure functions (unit-tested against
//! documented layouts); [`Driver`] implementations own sockets and pacing
//! details; [`DriverHost`] routes scheduler commands to drivers and is the
//! scheduler's [`marquee_sched::Sink`].

pub mod discovery;
pub mod govee;
pub mod hue;
pub mod lifx;
pub mod plugin;
pub mod proto;
pub mod sim;
pub mod stream;

use std::collections::HashMap;

use marquee_model::{Device, Rgb};
use marquee_sched::{OutputCommand, Sink};

#[derive(Debug, thiserror::Error)]
pub enum DriverError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("config: {0}")]
    Config(String),
    #[error("protocol: {0}")]
    Protocol(String),
}

pub type Result<T> = std::result::Result<T, DriverError>;

/// A driver delivers commands to the devices it owns.
pub trait Driver: Send {
    fn name(&self) -> &'static str;
    /// Prepare a session (enable streaming mode, open DTLS, …).
    fn open(&mut self, _d: &Device) -> Result<()> {
        Ok(())
    }
    fn apply(&mut self, d: &Device, cmd: &OutputCommand) -> Result<()>;
    /// End a session and give the device back (disable streaming, restore).
    fn close(&mut self, _d: &Device) -> Result<()> {
        Ok(())
    }
}

/// Collapse cells to one colour (for whole-light devices).
pub fn mean(cells: &[Rgb]) -> Rgb {
    if cells.is_empty() {
        return Rgb::BLACK;
    }
    let n = cells.len() as u32;
    let (r, g, b) = cells.iter().fold((0u32, 0u32, 0u32), |a, c| {
        (a.0 + c.r as u32, a.1 + c.g as u32, a.2 + c.b as u32)
    });
    Rgb::new((r / n) as u8, (g / n) as u8, (b / n) as u8)
}

/// Routes scheduler output to drivers by `device.driver`.
pub struct DriverHost {
    devices: HashMap<String, Device>,
    drivers: HashMap<String, Box<dyn Driver>>,
}

impl DriverHost {
    pub fn new(devices: &[Device]) -> Self {
        Self {
            devices: devices.iter().map(|d| (d.id.clone(), d.clone())).collect(),
            drivers: HashMap::new(),
        }
    }

    pub fn register(&mut self, key: &str, driver: Box<dyn Driver>) {
        self.drivers.insert(key.to_string(), driver);
    }

    /// Register the built-in drivers.
    pub fn with_builtin(mut self) -> Result<Self> {
        self.register("ddp", Box::new(stream::DdpDriver::new()?));
        self.register("wled", Box::new(stream::WledDriver::new()?));
        self.register("sacn", Box::new(stream::SacnDriver::new()?));
        self.register("govee", Box::new(govee::GoveeDriver::new()?));
        self.register("lifx", Box::new(lifx::LifxDriver::new()?));
        self.register(
            "hue-entertainment",
            Box::new(hue::HueEntertainmentDriver::new()),
        );
        Ok(self)
    }

    pub fn open_all(&mut self) -> Vec<(String, String)> {
        let mut errs = vec![];
        for d in self.devices.values().filter(|d| d.enabled) {
            if let Some(dr) = self.drivers.get_mut(&d.driver) {
                if let Err(e) = dr.open(d) {
                    errs.push((d.id.clone(), e.to_string()));
                }
            }
        }
        errs
    }

    pub fn close_all(&mut self) {
        for d in self.devices.values().filter(|d| d.enabled) {
            if let Some(dr) = self.drivers.get_mut(&d.driver) {
                let _ = dr.close(d);
            }
        }
    }
}

impl Sink for DriverHost {
    fn send(&mut self, device: &str, cmd: &OutputCommand) -> std::result::Result<(), String> {
        let d = self
            .devices
            .get(device)
            .ok_or_else(|| format!("unknown device {device}"))?;
        let dr = self
            .drivers
            .get_mut(&d.driver)
            .ok_or_else(|| format!("no driver {}", d.driver))?;
        dr.apply(d, cmd).map_err(|e| e.to_string())
    }
}
