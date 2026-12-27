//! Which windows are open and when the application ends
//! (`NavigationService.cs`).

/// A window of the application. There is at most one of each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Help,
    Main,
    Settings,
    Diagnostics,
    Upgrade,
}

impl Page {
    const ALL: [Self; 5] = [
        Self::Help,
        Self::Main,
        Self::Settings,
        Self::Diagnostics,
        Self::Upgrade,
    ];

    /// Closing the last of these closes the secondary windows too.
    fn is_main(self) -> bool {
        matches!(self, Self::Help | Self::Main | Self::Settings)
    }

    /// Opening one of these stops the application from exiting on its own.
    fn cancels_auto_exit(self) -> bool {
        matches!(self, Self::Settings | Self::Diagnostics | Self::Upgrade)
    }
}

/// What the user interface has to do, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Open(Page),
    Hide(Page),
    CancelAutoExit,
    CancelUpgrade,
    Shutdown,
}

/// The set of open windows.
#[derive(Debug, Default)]
pub struct Navigator {
    open: [bool; Page::ALL.len()],
}

impl Navigator {
    pub fn is_open(&self, page: Page) -> bool {
        self.open[page as usize]
    }

    pub fn any_open(&self) -> bool {
        self.open.contains(&true)
    }

    /// Opens a window. An open one is left as it is, not even raised.
    pub fn show(&mut self, page: Page) -> Vec<Effect> {
        let mut effects = Vec::new();
        self.show_into(page, &mut effects);
        effects
    }

    /// Closes a window. `upgrade_pending` says that an upgrade was asked for
    /// and its download is not complete.
    pub fn close(&mut self, page: Page, upgrade_pending: bool) -> Vec<Effect> {
        let mut effects = Vec::new();
        self.close_into(page, upgrade_pending, &mut effects);
        effects
    }

    fn show_into(&mut self, page: Page, effects: &mut Vec<Effect>) {
        if std::mem::replace(&mut self.open[page as usize], true) {
            return;
        }
        if page.cancels_auto_exit() {
            effects.push(Effect::CancelAutoExit);
        }
        effects.push(Effect::Open(page));
    }

    fn close_into(&mut self, page: Page, upgrade_pending: bool, effects: &mut Vec<Effect>) {
        if !std::mem::replace(&mut self.open[page as usize], false) {
            return;
        }
        // The window being closed counts until the others are handled.
        if page.is_main() && !Page::ALL.iter().any(|p| p.is_main() && self.is_open(*p)) {
            for other in Page::ALL {
                if self.open[other as usize] {
                    self.open[other as usize] = false;
                    effects.push(Effect::Hide(other));
                }
            }
        }
        effects.push(Effect::Hide(page));
        if self.any_open() {
            return;
        }
        if !upgrade_pending {
            effects.push(Effect::Shutdown);
        } else if page == Page::Upgrade {
            effects.extend([Effect::CancelUpgrade, Effect::Shutdown]);
        } else {
            self.show_into(Page::Upgrade, effects);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_opens_once() {
        let mut windows = Navigator::default();
        assert_eq!(windows.show(Page::Main), [Effect::Open(Page::Main)]);
        assert_eq!(windows.show(Page::Main), []);
        assert_eq!(
            windows.show(Page::Settings),
            [Effect::CancelAutoExit, Effect::Open(Page::Settings)]
        );
    }

    #[test]
    fn closing_the_last_main_window_takes_the_secondary_ones_along() {
        let mut windows = Navigator::default();
        windows.show(Page::Main);
        windows.show(Page::Diagnostics);
        assert_eq!(
            windows.close(Page::Main, false),
            [
                Effect::Hide(Page::Diagnostics),
                Effect::Hide(Page::Main),
                Effect::Shutdown
            ]
        );
        assert!(!windows.any_open());
    }

    #[test]
    fn another_main_window_keeps_the_application_running() {
        let mut windows = Navigator::default();
        windows.show(Page::Main);
        windows.show(Page::Settings);
        windows.show(Page::Diagnostics);
        assert_eq!(
            windows.close(Page::Settings, false),
            [Effect::Hide(Page::Settings)]
        );
        assert_eq!(windows.close(Page::Settings, false), []);
    }

    #[test]
    fn a_pending_upgrade_is_shown_before_exiting_and_closing_it_cancels() {
        let mut windows = Navigator::default();
        windows.show(Page::Main);
        assert_eq!(
            windows.close(Page::Main, true),
            [
                Effect::Hide(Page::Main),
                Effect::CancelAutoExit,
                Effect::Open(Page::Upgrade)
            ]
        );
        assert_eq!(
            windows.close(Page::Upgrade, true),
            [
                Effect::Hide(Page::Upgrade),
                Effect::CancelUpgrade,
                Effect::Shutdown
            ]
        );
    }
}
