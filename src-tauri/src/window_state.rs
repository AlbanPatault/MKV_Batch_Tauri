//! Size, position and maximized state of the window, kept with the settings from one start to the next.

use crate::AppState;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;
use tauri::{Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

/// Windows draws the title bar of a window placed at the top of the screen a few pixels above it
const TOP_MARGIN: i32 = 8;
/// Title bar, not part of the size set on the window
const TITLE_BAR: u32 = 40;

/// In physical pixels
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct WindowState {
    pub maximized: bool,
    /// Of the window when not maximized; None = never seen that way
    pub bounds: Option<Bounds>,
}

impl Default for WindowState {
    fn default() -> Self {
        WindowState { maximized: true, bounds: None }
    }
}

/// `b` as it is when most of it can be seen and its title bar reached, else brought back to the first screen.
fn fit(b: Bounds, screens: &[Bounds]) -> Bounds {
    let overlap = |a: i32, a_len: u32, b: i32, b_len: u32| {
        let end = (i64::from(a) + i64::from(a_len)).min(i64::from(b) + i64::from(b_len));
        (end - i64::from(a.max(b))).max(0)
    };
    let seen: i64 = screens.iter().map(|s| overlap(b.x, b.width, s.x, s.width) * overlap(b.y, b.height, s.y, s.height)).sum();
    let title = screens.iter().any(|s| {
        let below = i64::from(b.y) - i64::from(s.y);
        overlap(b.x, b.width, s.x, s.width) > 0 && below >= -i64::from(TOP_MARGIN) && below < i64::from(s.height) - i64::from(TITLE_BAR)
    });
    let Some(s) = screens.first() else { return b };
    if title && seen * 2 >= i64::from(b.width) * i64::from(b.height) {
        return b;
    }
    let room = s.height.saturating_sub(TITLE_BAR);
    let (width, height) = (b.width.min(s.width), b.height.min(room));
    Bounds { x: s.x + ((s.width - width) / 2) as i32, y: s.y + ((room - height) / 2) as i32, width, height }
}

/// Puts the window, still hidden, where it was. Maximizing comes when it is shown.
pub fn restore(w: &WebviewWindow, state: &WindowState) {
    let Some(bounds) = state.bounds else { return };
    // The main screen first: this is where a lost window comes back
    let screens: Vec<Bounds> = (w.primary_monitor().ok().flatten().into_iter())
        .chain(w.available_monitors().unwrap_or_default())
        .map(|m| {
            let a = m.work_area();
            Bounds { x: a.position.x, y: a.position.y, width: a.size.width, height: a.size.height }
        })
        .collect();
    // The main screen is in both lists
    let mut unique: Vec<Bounds> = Vec::new();
    for s in screens {
        if !unique.contains(&s) {
            unique.push(s);
        }
    }
    let b = fit(bounds, &unique);
    // Position first: a screen with another scale changes the size
    let _ = w.set_position(PhysicalPosition::new(b.x, b.y));
    let _ = w.set_size(PhysicalSize::new(b.width, b.height));
}

/// Saves the state of the window if it changed. Nothing to learn from a hidden or minimized window.
pub fn remember(w: &WebviewWindow) {
    let read = || -> tauri::Result<Option<(bool, Bounds)>> {
        if !w.is_visible()? || w.is_minimized()? {
            return Ok(None);
        }
        let (p, s) = (w.outer_position()?, w.inner_size()?);
        Ok(Some((w.is_maximized()?, Bounds { x: p.x, y: p.y, width: s.width, height: s.height })))
    };
    // Asked before taking the lock: the answers come from the main thread, which may be waiting for it
    let Ok(Some((maximized, bounds))) = read() else { return };
    let state = w.state::<Arc<AppState>>();
    let mut settings = state.settings.lock().unwrap();
    let bounds = if maximized { settings.window.bounds } else { Some(bounds) };
    let new = WindowState { maximized, bounds };
    if settings.window != new {
        settings.window = new;
        let _ = state.settings_file.save(&*settings);
    }
}

/// Remembers the window once it has stopped moving, so that nothing is lost if Windows shuts down.
/// Not done at each event: when maximizing, the new position comes before the window says it is maximized.
pub fn watch(w: WebviewWindow, moved: Receiver<()>) {
    std::thread::spawn(move || {
        while moved.recv().is_ok() {
            while moved.recv_timeout(Duration::from_millis(400)).is_ok() {}
            remember(&w);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn b(x: i32, y: i32, width: u32, height: u32) -> Bounds {
        Bounds { x, y, width, height }
    }
    const MAIN: Bounds = b(0, 0, 1920, 1040);
    const LEFT: Bounds = b(-1920, 0, 1920, 1080);

    #[test]
    fn keeps_a_window_that_can_be_seen() {
        for w in [b(100, 50, 1280, 800), b(-1800, 20, 1280, 800), b(-600, 50, 1280, 800), b(-8, -8, 960, 1000), b(1200, 300, 1280, 800)] {
            assert_eq!(fit(w, &[MAIN, LEFT]), w);
        }
        // No screen known: nothing to compare with
        assert_eq!(fit(b(5000, 0, 1280, 800), &[]), b(5000, 0, 1280, 800));
    }

    #[test]
    fn brings_back_a_window_whose_screen_is_gone() {
        assert_eq!(fit(b(-1800, 20, 1280, 800), &[MAIN]), b(320, 100, 1280, 800));
        // Title bar above the screen
        assert_eq!(fit(b(100, -200, 1280, 800), &[MAIN]), b(320, 100, 1280, 800));
        // Larger than the screen left
        assert_eq!(fit(b(2000, 100, 3000, 1800), &[MAIN]), b(0, 0, 1920, 1000));
        assert_eq!(fit(b(100, 100, 3000, 1800), &[MAIN]), b(0, 0, 1920, 1000));
    }

    #[test]
    fn first_start_is_maximized_and_older_settings_still_load() {
        let s: crate::settings::Settings = serde_json::from_str(r#"{"theme":"light"}"#).unwrap();
        assert_eq!((s.theme.as_str(), s.window), ("light", WindowState { maximized: true, bounds: None }));
    }
}
