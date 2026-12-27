//! The help window shown when the program is started without arguments.

use std::rc::Rc;
use std::time::Duration;

use fc_core::APP_VERSION;
use fc_i18n::{Key, english};
use slint::{CloseRequestResponse, ComponentHandle as _, SharedPixelBuffer, Timer, TimerMode};

use super::{App, ui, widgets, with_app};
use crate::animation::Animation;
use crate::navigation::Page;

static USAGE: &[u8] = include_bytes!("../../assets/FileConverterUsage.gif");

pub struct Help {
    window: ui::HelpWindow,
    player: Rc<Timer>,
}

impl Help {
    pub fn hide(&self) {
        self.player.stop();
        let _ = self.window.hide();
    }
}

fn frame(animation: &Animation) -> slint::Image {
    let (width, height) = animation.size();
    slint::Image::from_rgba8(SharedPixelBuffer::clone_from_slice(
        animation.canvas(),
        width,
        height,
    ))
}

/// Shows the next frame and schedules the one after.
fn play(mut animation: Animation, window: slint::Weak<ui::HelpWindow>, player: Rc<Timer>) {
    let Some(shown) = window.upgrade() else {
        return;
    };
    let Ok(delay) = animation.advance() else {
        return;
    };
    shown.set_usage(frame(&animation));
    let mut pending = Some(animation);
    let timer = Rc::downgrade(&player);
    player.start(TimerMode::SingleShot, delay, move || {
        if let (Some(animation), Some(player)) = (pending.take(), timer.upgrade()) {
            play(animation, window.clone(), player);
        }
    });
}

pub fn open(app: &Rc<App>) -> Result<(), slint::PlatformError> {
    let window = ui::HelpWindow::new()?;
    let strings = app.strings();
    window.set_window_title(english::window_title(APP_VERSION).into());
    window.set_help1(strings.get(Key::FileConverterStartHelp1).into());
    window.set_help2(strings.get(Key::FileConverterStartHelp2).into());
    window.set_help3(strings.get(Key::FileConverterStartHelp3).into());
    window.set_ok(strings.get(Key::Ok).into());

    window.on_accepted(|| with_app(|app| app.close(Page::Help)));
    window.window().on_close_requested(|| {
        with_app(|app| app.close(Page::Help));
        CloseRequestResponse::KeepWindowShown
    });
    window.show()?;
    widgets::center(&window);

    let player = Rc::new(Timer::default());
    if let Ok(animation) = Animation::new(USAGE) {
        let (weak, timer) = (window.as_weak(), Rc::clone(&player));
        // Started from the event loop so that the window appears first.
        Timer::single_shot(Duration::ZERO, move || play(animation, weak, timer));
    }
    app.windows.borrow_mut().help = Some(Help { window, player });
    Ok(())
}
