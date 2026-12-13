//! Shared native components used by the per-user Windows application.
#![cfg(windows)]

mod appearance;
pub mod frame;

pub mod browser;
pub mod capture;
pub mod consent;
pub mod desktop;
pub mod dialog;
pub mod installation;
pub mod loader;
mod package_files;
pub mod view;
pub mod worker;
