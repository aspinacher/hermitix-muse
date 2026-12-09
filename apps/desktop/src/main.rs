#![windows_subsystem = "windows"]

use gtk::glib;
use gtk::prelude::*;

mod history_window;
pub(crate) mod library_build;
mod library_import_export;
mod library_window;
mod prefs;
mod ui;
mod ui_archive;
pub(crate) mod ui_build;
mod ui_css;
mod ui_draw;
mod ui_layout;
mod ui_prefs;
mod ui_projects;
mod ui_purpose;
mod ui_settings;
mod ui_shell;
mod ui_shortcuts;
mod ui_views;

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder().application_id("com.hermitix.Muse").build();
    app.connect_activate(ui_build::build);
    app.run()
}

pub(crate) fn run_bg<T, F, G>(work: F, on_done: G)
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
    G: FnOnce(T) + 'static,
{
    let (sender, receiver) = std::sync::mpsc::channel::<T>();
    std::thread::spawn(move || {
        let _ = sender.send(work());
    });
    let mut on_done = Some(on_done);
    glib::timeout_add_local(std::time::Duration::from_millis(80), move || match receiver.try_recv() {
        Ok(value) => {
            if let Some(done) = on_done.take() {
                done(value);
            }
            glib::ControlFlow::Break
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
    });
}
