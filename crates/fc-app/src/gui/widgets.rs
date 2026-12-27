//! Conversions from view model values to Slint values, and window placement.

use std::time::Duration;

use slint::winit_030::WinitWindowAccessor as _;
use slint::winit_030::winit::dpi::PhysicalPosition;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::ui;
use crate::markdown::{self, Block};

pub fn model<T: Clone + 'static>(items: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from_iter(items))
}

/// Updates a model in place, so that the elements of unchanged rows, and the
/// pointer they may be holding, survive.
pub fn update<T: Clone + PartialEq + 'static>(target: &VecModel<T>, items: Vec<T>) {
    let shared = target.row_count().min(items.len());
    while target.row_count() > items.len() {
        target.remove(target.row_count() - 1);
    }
    for (index, item) in items.into_iter().enumerate() {
        if index >= shared {
            target.push(item);
        } else if target.row_data(index).as_ref() != Some(&item) {
            target.set_row_data(index, item);
        }
    }
}

pub fn item(text: impl Into<SharedString>) -> ui::DropItem {
    ui::DropItem {
        text: text.into(),
        header: false,
    }
}

fn styled(text: &str) -> slint::StyledText {
    slint::StyledText::from_markdown(text)
        .unwrap_or_else(|_| slint::StyledText::from_plain_text(text))
}

pub fn markdown_blocks(text: &str) -> ModelRc<ui::MarkdownBlock> {
    model(markdown::blocks(text).into_iter().map(|block| {
        let (level, bullet, text) = match block {
            Block::Heading(level, text) => (i32::from(level), false, text),
            Block::Bullet(text) => (0, true, text),
            Block::Paragraph(text) => (0, false, text),
        };
        ui::MarkdownBlock {
            level,
            bullet,
            text: styled(&text),
        }
    }))
}

/// Centres a window on its monitor once it exists (`CenterScreen`).
pub fn center<C: ComponentHandle + 'static>(component: &C) {
    center_later(component.as_weak(), 10);
}

fn center_later<C: ComponentHandle + 'static>(weak: slint::Weak<C>, attempts: u8) {
    // The native window is created once the event loop runs.
    slint::Timer::single_shot(Duration::from_millis(1), move || {
        let Some(component) = weak.upgrade() else {
            return;
        };
        if !place_in_middle(component.window()) && attempts > 0 {
            center_later(component.as_weak(), attempts - 1);
        }
    });
}

fn place_in_middle(window: &slint::Window) -> bool {
    window
        .with_winit_window(|native| {
            let Some(monitor) = native.current_monitor() else {
                return;
            };
            let (screen, size) = (monitor.size(), native.outer_size());
            let origin = monitor.position();
            let offset = |screen: u32, size: u32| (screen as i32 - size as i32).max(0) / 2;
            native.set_outer_position(PhysicalPosition::new(
                origin.x + offset(screen.width, size.width),
                origin.y + offset(screen.height, size.height),
            ));
        })
        .is_some()
}
