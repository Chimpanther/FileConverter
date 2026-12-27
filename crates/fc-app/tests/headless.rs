//! The launches that open no window must do their work on a machine where no
//! graphics backend can be set up, as the installer's custom actions may be.
#![cfg(windows)]

use std::path::Path;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;

use fc_app::gui::{Config, run_with};
use fc_app::upgrade::{Http, HttpError};
use slint::platform::{Platform, WindowAdapter};

struct Offline;

impl Http for Offline {
    fn get(&self, url: &str) -> Result<Vec<u8>, HttpError> {
        panic!("unexpected request of {url}");
    }

    fn download(
        &self,
        url: &str,
        _path: &Path,
        _progress: &mut dyn FnMut(i32),
    ) -> Result<(), HttpError> {
        panic!("unexpected download of {url}");
    }
}

struct NoGraphics;

impl Platform for NoGraphics {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Err("no graphics".into())
    }
}

#[test]
fn post_install_needs_no_graphics_backend() {
    // Choosing a backend fails once a platform is set on this thread.
    slint::platform::set_platform(Box::new(NoGraphics)).expect("first platform");

    let root = std::env::temp_dir().join(format!("fc-app-headless-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (user, application) = (root.join("user"), root.join("app"));
    std::fs::create_dir_all(&user).expect("temporary folder");
    std::fs::create_dir_all(&application).expect("temporary folder");
    std::fs::write(
        application.join("Settings.default.xml"),
        include_str!("../../../Application/FileConverter/Settings.default.xml"),
    )
    .expect("writable");

    let code = run_with(Config {
        args: vec![
            "FileConverter.exe".to_owned(),
            "--post-install-init".to_owned(),
        ],
        user_data_dir: user.clone(),
        application_dir: application,
        http: Arc::new(Offline),
    });

    assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::SUCCESS));
    assert!(user.join("Settings.user.xml").is_file());
    let _ = std::fs::remove_dir_all(&root);
}
