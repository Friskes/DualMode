//! DualMode: переключает двухрежимный монитор (4K 240 Гц / 1080p 480 Гц и подобные) и сохраняет окна на своих местах.
//!
//! Программ две. `dualmode` живёт в трее и делает всю работу, `dualmode-window` - её окно: отдельный процесс, который
//! есть, только пока окно открыто, поэтому игре он ничего не стоит.

pub mod app;
pub mod autostart;
pub mod config;
pub mod ddc;
pub mod edid;
pub mod engine;
pub mod games;
pub mod geom;
pub mod history;
pub mod journal;
pub mod known;
pub mod lang;
pub mod layout;
pub mod logo;
pub mod monitors;
pub mod registry;
pub mod restore;
pub mod signals;
pub mod starts;
pub mod tray;
pub mod wins;
