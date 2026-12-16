mod draw;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use gtk::glib::translate::ToGlibPtr;
use gtk::prelude::*;
use gtk::{cairo, gdk, glib};
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::ipc::Command;
use crate::model::Snapshot;
use crate::paths;
use crate::sampler::Sampler;

const LONG_PRESS_MS: u64 = 600;
const LONG_PRESS_TOLERANCE: f64 = 8.0;

struct UiState {
    config: Config,
    layout: draw::BarLayout,
    value_widths: Vec<i32>,
    drag: Option<DragState>,
    press: Option<PressState>,
    press_generation: u64,
    position_override: Option<(i32, i32)>,
    config_path: PathBuf,
    last_timestamp: u64,
}

#[derive(Clone, Copy)]
struct DragState {
    start_root_x: f64,
    start_root_y: f64,
    start_window_x: i32,
    start_window_y: i32,
}

#[derive(Clone, Copy)]
struct PressState {
    start_root_x: f64,
    start_root_y: f64,
    generation: u64,
}

#[derive(Debug, Serialize, Deserialize)]
struct SavedPosition {
    x: i32,
    y: i32,
}

pub fn run(config: Config, config_path: PathBuf, commands: Receiver<Command>) -> Result<()> {
    gtk::init().context("initialize GTK")?;

    let snapshot = Arc::new(Mutex::new(Snapshot::default()));
    let sampler_snapshot = Arc::clone(&snapshot);
    let interval = config.general.interval_ms;
    let sampler_general = config.general.clone();
    std::thread::Builder::new()
        .name("hudbar-sampler".into())
        .spawn(move || {
            let mut sampler = Sampler::new(&sampler_general);
            loop {
                let sample = sampler.sample();
                if let Ok(mut guard) = sampler_snapshot.lock() {
                    *guard = sample;
                }
                std::thread::sleep(Duration::from_millis(interval));
            }
        })
        .context("spawn sampler thread")?;

    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title("hudbar");
    window.set_decorated(false);
    window.set_resizable(false);
    window.set_skip_taskbar_hint(true);
    window.set_skip_pager_hint(true);
    window.set_keep_above(config.general.always_on_top);
    window.set_accept_focus(false);
    window.set_focus_on_map(false);
    window.set_type_hint(gdk::WindowTypeHint::Utility);
    window.set_app_paintable(true);

    let screen = gtk::prelude::WidgetExt::screen(&window).context("no GDK screen")?;
    if let Some(visual) = screen.rgba_visual() {
        window.set_visual(Some(&visual));
    }
    let provider = gtk::CssProvider::new();
    if let Err(error) = provider.load_from_data(b"window { background-color: transparent; }") {
        log::warn!("could not load CSS: {error}");
    }
    gtk::StyleContext::add_provider_for_screen(
        &screen,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    let area = gtk::DrawingArea::new();
    area.add_events(
        gdk::EventMask::BUTTON_PRESS_MASK
            | gdk::EventMask::BUTTON_RELEASE_MASK
            | gdk::EventMask::POINTER_MOTION_MASK,
    );
    window.add(&area);

    let mut value_widths = draw::initial_widths(&area, &config);
    let layout = draw::measure(&area, &config, &Snapshot::default(), &mut value_widths);
    area.set_size_request(layout.width, layout.height);
    window.resize(layout.width, layout.height);

    let state = Rc::new(RefCell::new(UiState {
        config,
        layout,
        value_widths,
        drag: None,
        press: None,
        press_generation: 0,
        position_override: load_position(),
        config_path,
        last_timestamp: 0,
    }));

    {
        let draw_state = Rc::clone(&state);
        let draw_snapshot = Arc::clone(&snapshot);
        area.connect_draw(move |area, ctx| {
            let state = draw_state.borrow();
            let snapshot = draw_snapshot
                .lock()
                .map(|guard| guard.clone())
                .unwrap_or_default();
            draw::paint(
                ctx,
                area,
                &state.layout,
                &state.config,
                &snapshot,
                gtk::prelude::WidgetExt::screen(area)
                    .map(|screen| screen.is_composited())
                    .unwrap_or(false),
            );
            glib::Propagation::Proceed
        });
    }

    {
        let press_state = Rc::clone(&state);
        let press_window = window.clone();
        area.connect_button_press_event(move |_, event| {
            if event.button() == 1 {
                let (root_x, root_y) = event.root();
                let mut state = press_state.borrow_mut();
                state.press_generation = state.press_generation.wrapping_add(1);
                let generation = state.press_generation;
                state.press = Some(PressState {
                    start_root_x: root_x,
                    start_root_y: root_y,
                    generation,
                });
                let timeout_state = Rc::clone(&press_state);
                let timeout_window = press_window.clone();
                glib::timeout_add_local_once(Duration::from_millis(LONG_PRESS_MS), move || {
                    let mut state = timeout_state.borrow_mut();
                    let Some(press) = state.press.filter(|press| press.generation == generation)
                    else {
                        return;
                    };
                    let (root_x, root_y) =
                        pointer_root_position().unwrap_or((press.start_root_x, press.start_root_y));
                    let (window_x, window_y) = timeout_window.position();
                    state.press = None;
                    state.drag = Some(DragState {
                        start_root_x: root_x,
                        start_root_y: root_y,
                        start_window_x: window_x,
                        start_window_y: window_y,
                    });
                });
            }
            glib::Propagation::Proceed
        });
    }

    {
        let motion_state = Rc::clone(&state);
        let motion_window = window.clone();
        area.connect_motion_notify_event(move |_, event| {
            let mut state = motion_state.borrow_mut();
            let (root_x, root_y) = event.root();
            if let Some(press) = state.press {
                if (root_x - press.start_root_x).hypot(root_y - press.start_root_y)
                    > LONG_PRESS_TOLERANCE
                {
                    state.press = None;
                }
                return glib::Propagation::Proceed;
            }
            let drag = state.drag.map(|drag| {
                (
                    drag.start_root_x,
                    drag.start_root_y,
                    drag.start_window_x,
                    drag.start_window_y,
                )
            });
            if let Some((start_root_x, start_root_y, start_window_x, start_window_y)) = drag {
                let x = start_window_x + (root_x - start_root_x) as i32;
                let y = start_window_y + (root_y - start_root_y) as i32;
                motion_window.move_(x, y);
                state.position_override = Some((x, y));
            }
            glib::Propagation::Proceed
        });
    }

    {
        let release_state = Rc::clone(&state);
        area.connect_button_release_event(move |_, event| {
            if event.button() == 1 {
                let mut state = release_state.borrow_mut();
                state.press = None;
                state.drag = None;
                if let Some((x, y)) = state.position_override {
                    save_position(x, y);
                }
            }
            glib::Propagation::Proceed
        });
    }

    {
        let realize_state = Rc::clone(&state);
        window.connect_realize(move |window| {
            apply_window(window, &realize_state.borrow().config);
        });
    }

    {
        let timer_state = Rc::clone(&state);
        let timer_snapshot = Arc::clone(&snapshot);
        let timer_window = window.clone();
        let timer_area = area.clone();
        glib::timeout_add_local(Duration::from_millis(200), move || {
            while let Ok(command) = commands.try_recv() {
                match command {
                    Command::Toggle => toggle_window(&timer_window, &timer_state.borrow()),
                    Command::Show => show_window(&timer_window, &timer_state.borrow()),
                    Command::Hide => timer_window.hide(),
                    Command::Reload => {
                        reload(&mut timer_state.borrow_mut(), &timer_area, &timer_window)
                    }
                    Command::Quit => gtk::main_quit(),
                    Command::Status => {}
                }
            }

            let timestamp = timer_snapshot
                .lock()
                .map(|guard| guard.timestamp_ms())
                .unwrap_or(0);
            let mut state = timer_state.borrow_mut();
            if timestamp != state.last_timestamp {
                state.last_timestamp = timestamp;
                let snapshot = timer_snapshot
                    .lock()
                    .map(|guard| guard.clone())
                    .unwrap_or_default();
                let layout = {
                    let state_ref = &mut *state;
                    draw::measure(
                        &timer_area,
                        &state_ref.config,
                        &snapshot,
                        &mut state_ref.value_widths,
                    )
                };
                if layout.width != state.layout.width || layout.height != state.layout.height {
                    state.layout = layout;
                    timer_area.set_size_request(state.layout.width, state.layout.height);
                    timer_window.resize(state.layout.width, state.layout.height);
                    position_window(&timer_window, &state);
                } else {
                    state.layout = layout;
                }
                timer_area.queue_draw();
            }
            glib::ControlFlow::Continue
        });
    }

    if state.borrow().config.general.start_hidden {
        window.hide();
    } else {
        show_window(&window, &state.borrow());
    }

    gtk::main();
    Ok(())
}

fn show_window(window: &gtk::Window, state: &UiState) {
    window.show_all();
    window.deiconify();
    window.present();
    apply_window(window, &state.config);
    position_window(window, state);
}

fn toggle_window(window: &gtk::Window, state: &UiState) {
    if window.is_visible() && !is_iconified(window) {
        window.hide();
    } else {
        show_window(window, state);
    }
}

fn is_iconified(window: &gtk::Window) -> bool {
    window
        .window()
        .map(|gdk_window| gdk_window.state().contains(gdk::WindowState::ICONIFIED))
        .unwrap_or(false)
}

fn apply_window(window: &gtk::Window, config: &Config) {
    window.set_keep_above(config.general.always_on_top);
    if let Some(gdk_window) = window.window() {
        // GTK3's X11 backend ignores set_pass_through, so clear the input
        // region explicitly to let pointer events reach the window below.
        if config.general.click_through {
            let empty = cairo::Region::create();
            gdk_window.input_shape_combine_region(&empty, 0, 0);
        } else {
            unsafe {
                gdk::ffi::gdk_window_input_shape_combine_region(
                    gdk_window.to_glib_none().0,
                    std::ptr::null_mut(),
                    0,
                    0,
                );
            }
        }
        gdk_window.set_pass_through(config.general.click_through);
    }
}

fn pointer_root_position() -> Option<(f64, f64)> {
    let display = gdk::Display::default()?;
    let seat = display.default_seat()?;
    let pointer = seat.pointer()?;
    let (_, x, y) = pointer.position_double();
    Some((x, y))
}

fn reload(state: &mut UiState, area: &gtk::DrawingArea, window: &gtk::Window) {
    match Config::load(Some(state.config_path.clone())) {
        Ok((config, _)) => {
            state.config = config;
            state.value_widths = draw::initial_widths(area, &state.config);
            state.layout = draw::measure(
                area,
                &state.config,
                &Snapshot::default(),
                &mut state.value_widths,
            );
            area.set_size_request(state.layout.width, state.layout.height);
            window.resize(state.layout.width, state.layout.height);
            apply_window(window, &state.config);
            position_window(window, state);
            area.queue_draw();
        }
        Err(error) => log::warn!("config reload failed: {error:#}"),
    }
}

fn position_window(window: &gtk::Window, state: &UiState) {
    let display = window.display();
    let monitor = monitor_for(&display, &state.config.general.monitor);
    let Some(monitor) = monitor else {
        return;
    };
    let workarea = monitor.workarea();
    let width = state.layout.width;
    let height = state.layout.height;

    let (mut x, mut y) = if let Some((x, y)) = state.position_override {
        (x, y)
    } else {
        let position = state.config.general.position.as_str();
        let left = workarea.x() + state.config.general.margin_x;
        let right = workarea.x() + workarea.width() - width - state.config.general.margin_x;
        let top = workarea.y() + state.config.general.margin_y;
        let bottom = workarea.y() + workarea.height() - height - state.config.general.margin_y;
        let center = workarea.x() + (workarea.width() - width) / 2;
        let middle = workarea.y() + (workarea.height() - height) / 2;
        match position {
            "top-left" => (left, top),
            "top-center" => (center, top),
            "top-right" => (right, top),
            "middle-left" => (left, middle),
            "middle-center" => (center, middle),
            "middle-right" => (right, middle),
            "bottom-left" => (left, bottom),
            "bottom-center" => (center, bottom),
            "bottom-right" => (right, bottom),
            _ => (right, top),
        }
    };

    x += state.config.general.offset_x;
    y += state.config.general.offset_y;
    let max_x = (workarea.x() + workarea.width() - width).max(workarea.x());
    let max_y = (workarea.y() + workarea.height() - height).max(workarea.y());
    x = x.clamp(workarea.x(), max_x);
    y = y.clamp(workarea.y(), max_y);
    window.move_(x, y);
}

fn monitor_for(display: &gdk::Display, choice: &str) -> Option<gdk::Monitor> {
    if choice == "primary" {
        display.primary_monitor().or_else(|| display.monitor(0))
    } else {
        choice
            .parse::<i32>()
            .ok()
            .and_then(|index| display.monitor(index))
    }
}

fn load_position() -> Option<(i32, i32)> {
    let path = paths::position_path().ok()?;
    let text = std::fs::read_to_string(path).ok()?;
    let saved: SavedPosition = serde_json::from_str(&text).ok()?;
    Some((saved.x, saved.y))
}

fn save_position(x: i32, y: i32) {
    let Some(path) = paths::position_path().ok() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let saved = SavedPosition { x, y };
    match serde_json::to_string_pretty(&saved) {
        Ok(text) => {
            if let Err(error) = std::fs::write(&path, text) {
                log::warn!("could not save position to {}: {error}", path.display());
            }
        }
        Err(error) => log::warn!("could not serialize position: {error}"),
    }
}
