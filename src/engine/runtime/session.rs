mod keyboard;
mod manager;
pub(crate) mod records;
pub(crate) mod temp;
mod terminal;
pub(crate) use manager::Manager;
mod observation;
pub(crate) use observation::{PathWatch, wait_for_path};
