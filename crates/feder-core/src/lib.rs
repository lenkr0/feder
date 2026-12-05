//! Platform-independent core of Feder.
//!
//! - the device model ([`DeviceInfo`], [`Battery`], [`Capability`]),
//! - the [`Device`] and [`DeviceBackend`] traits that protocol crates implement,
//! - the [`Registry`] that keeps track of all devices,
//! - the embedded device database ([`db`]),
//! - transport traits for HID and byte streams ([`transport`]),
//! - a [`mock`] backend for demos and tests,
//! - settings and a small file logger,
//! - the [`write`] path: plan, consent, backup, write, read back.
//!
//! Nothing in this crate talks to Windows; platform code lives in `feder-win`.

pub mod battery;
pub mod button;
pub mod capability;
pub mod capture;
pub mod conflict;
pub mod db;
pub mod device;
pub mod error;
pub mod guard;
pub mod i18n;
pub mod logging;
pub mod mock;
pub mod po;
pub mod registry;
pub mod settings;
pub mod transport;
pub mod update;
pub mod write;

pub use battery::{Battery, ChargeState};
pub use capability::{Capability, CapabilityKind, KeySlot, LightZone, NoiseMode};
pub use device::{
    BackendEvent, Connection, Device, DeviceBackend, DeviceId, DeviceInfo, DeviceKind, Family,
};
pub use error::{Error, Result};
pub use registry::{DeviceView, Registry, RegistryEvent};
pub use settings::{Language, Scheme, Settings};
pub use write::{
    Backup, ConfigDevice, DeviceSettings, DpiConfig, KeyBacklight, LayoutInfo, LayoutSource,
    RgbLight, Storage, WriteConsent, WritePlan, WriteStep, ZoneLight,
};
