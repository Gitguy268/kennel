#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod back;
mod catalogue;
mod disc;
mod download;
mod engine;
mod logic;
mod mac_guest;
mod machine;
mod qemu;
mod qmp;
mod ui;
mod windows;

use cpui_desktop::{Acquired, SingleInstance};
use machine::Kennel;
use std::sync::Arc;

/// A result whose error is a sentence for the user.
pub type Res<T> = Result<T, String>;

const ID: &str = "io.github.gitguy268.kennel";

fn main() {
    // Two Kennels would work on the same machines without knowing it.
    let instance = match SingleInstance::acquire(ID) {
        Ok(Acquired::Held(instance)) => Some(instance),
        Ok(Acquired::Forwarded) => return,
        Err(e) => {
            eprintln!("Cannot tell whether Kennel already runs: {e}");
            None
        }
    };
    let data = dirs::data_local_dir().expect("a folder for the data of apps").join(ID);
    let kennel = Arc::new(Kennel::new(data, &dirs::home_dir().expect("a home folder")));
    let fresh = kennel.clone();
    std::thread::spawn(move || catalogue::refresh(&fresh.data));
    // Machines are programs of their own: they stay on when Kennel closes.
    cpui::run(ui::options(), ui::Main::new(Arc::new(back::Real::new(kennel)), instance)).expect("the window could not be made");
}
