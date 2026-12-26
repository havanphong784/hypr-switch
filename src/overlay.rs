use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    os::fd::AsRawFd,
    path::PathBuf,
    process::Command,
    rc::Rc,
    time::Duration,
};

use gtk::{
    Application, ApplicationWindow, Box as GtkBox, Label, Orientation, Picture, gdk, glib,
    prelude::*,
};
use hyprshell_exec_lib::wayland_capture::CaptureManager;
use serde_json::Value;

#[derive(Clone)]
struct Client {
    id: u64,
    address: String,
    workspace: i64,
    title: String,
    app: String,
}

fn clients() -> Vec<Client> {
    let Ok(output) = Command::new("hyprctl").args(["-j", "clients"]).output() else {
        return Vec::new();
    };
    let Ok(data) = serde_json::from_slice::<Value>(&output.stdout) else {
        return Vec::new();
    };
    data.as_array()
        .into_iter()
        .flatten()
        .filter_map(|client| {
            let address = client.get("address")?.as_str()?.to_string();
            let id = u64::from_str_radix(address.trim_start_matches("0x"), 16).ok()?;
            let workspace = client.get("workspace")?.get("id")?.as_i64()?;
            let app = client
                .get("class")
                .and_then(Value::as_str)
                .unwrap_or("window")
                .to_string();
            let title = client
                .get("title")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(&app)
                .to_string();
            Some(Client {
                id,
                address,
                workspace,
                title,
                app,
            })
        })
        .collect()
}

fn session() -> Option<(Vec<String>, String)> {
    let root = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache")
        });
    let path = root.join("hypr-switch/alt-tab-session.json");
    let data: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let windows = data
        .get("windows")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();
    let index = data.get("window_index")?.as_u64()? as usize;
    let selected = windows.get(index)?.clone();
    Some((windows, selected))
}

// Keep the nearest neighbours on either side, wrapping in focus order.
// For even counts leave the unmatched slot empty rather than duplicating a window.
fn slots(count: usize, index: usize) -> impl Iterator<Item = (i32, Option<usize>)> {
    let radius = (count / 2).min(2) as i32;
    (-radius..=radius).map(move |offset| {
        let slot = (count > 0 && !(offset < 0 && -offset as usize * 2 == count))
            .then(|| (index + count).wrapping_add_signed(offset as isize) % count);
        (offset, slot)
    })
}

fn invoke(args: &[&str]) -> glib::Propagation {
    if let Some(cli) = std::env::var_os("HYPR_SWITCH_CLI") {
        // Serialize with the launcher's session lock before Alt release.
        let _ = Command::new(cli).args(args).status();
    }
    glib::Propagation::Stop
}

fn main() {
    let app = Application::builder()
        .application_id("dev.hyprswitch.Preview")
        .build();
    app.connect_activate(|app| {
        let win = ApplicationWindow::builder()
            .application(app)
            .title("Window switcher")
            .decorated(false)
            .resizable(false)
            .build();
        win.set_modal(true);
        let root = GtkBox::new(Orientation::Vertical, 0);
        root.set_margin_top(8);
        root.set_margin_bottom(16);
        win.add_css_class("switcher");
        win.add_css_class(&std::env::var("HYPR_SWITCH_DESIGN").unwrap_or_else(|_| "lithic".into()));
        let row = GtkBox::new(Orientation::Horizontal, 12);
        row.set_halign(gtk::Align::Center);
        root.append(&row);
        let size = Rc::new(std::cell::Cell::new(480));
        let layout = size.clone();
        win.connect_map(move |window| {
            if window
                .renderer()
                .is_some_and(|r| r.type_().name().contains("Cairo"))
            {
                window.add_css_class("flat");
            }
            if let Some(surface) = window.surface() {
                if let Some(monitor) = surface.display().monitor_at_surface(&surface) {
                    let area = monitor.geometry();
                    layout.set(
                        ((area.width() - 68) * 51 / 100)
                            .min(area.height())
                            .clamp(160, 1200),
                    );
                }
            }
        });
        let keys = gtk::EventControllerKey::new();

        keys.connect_key_pressed(move |_, key, _, _| {
            let delta = match key {
                gdk::Key::Left | gdk::Key::ISO_Left_Tab => -1,
                gdk::Key::Right => 1,
                gdk::Key::Up => -1,
                gdk::Key::Down => 1,
                gdk::Key::Escape => return invoke(&["cancel"]),
                gdk::Key::Return => return invoke(&["commit"]),
                _ => return glib::Propagation::Proceed,
            };
            invoke(&["move", &delta.to_string()])
        });
        win.add_controller(keys);
        win.set_child(Some(&root));
        let css = gtk::CssProvider::new();
        css.load_from_string(include_str!("overlay.css"));
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &css,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        // Reserve the deck before mapping so the compositor centers the complete picker.
        if let Some((order, _)) = session() {
            let monitors = gtk::prelude::WidgetExt::display(&win).monitors();
            if let Some(monitor) = monitors
                .item(0)
                .and_then(|m| m.downcast::<gdk::Monitor>().ok())
            {
                let area = monitor.geometry();
                let width = ((area.width() - 68) * 51 / 100)
                    .min(area.height())
                    .clamp(160, 1200);
                size.set(width);
                let height = width * 47 / 100;
                let sides = (order.len() / 2).min(2) as i32 * 2;
                row.set_size_request(width + sides * (width * 19 / 100 + 12), height);
                row.set_margin_start(height / 6 + 8);
                row.set_margin_end(height / 6 + 8);
            }
        }
        win.present();

        let display = gdk::Display::default().expect("no GDK display");
        let manager = Rc::new(RefCell::new(None::<CaptureManager>));
        let pictures = Rc::new(RefCell::new(HashMap::<u64, Picture>::new()));
        let textures = Rc::new(RefCell::new(HashMap::<u64, gdk::Texture>::new()));
        let card_signature = Rc::new(RefCell::new(String::new()));
        let row_ref = row.clone();
        let manager_ref = manager.clone();
        let pictures_ref = pictures.clone();
        let textures_ref = textures.clone();
        let signature_ref = card_signature.clone();
        let display_ref = display.clone();

        glib::timeout_add_local(Duration::from_millis(30), move || {
            let Some((order, selected)) = session() else {
                win.close();
                return glib::ControlFlow::Break;
            };
            let live_clients = clients();
            let lookup: HashMap<&str, &Client> = live_clients
                .iter()
                .map(|client| (client.address.as_str(), client))
                .collect();
            let ordered: Vec<&Client> = order
                .iter()
                .filter_map(|address| lookup.get(address.as_str()).copied())
                .filter(|client| !client.app.starts_with("dev.hyprswitch"))
                .collect();
            let index = ordered
                .iter()
                .position(|c| c.address == selected)
                .unwrap_or(0);
            let width = size.get();
            let signature = format!(
                "{width}:{index}:{:?}",
                ordered
                    .iter()
                    .map(|client| (
                        &client.address,
                        &client.title,
                        &client.app,
                        client.workspace
                    ))
                    .collect::<Vec<_>>()
            );
            if *signature_ref.borrow() != signature {
                while let Some(child) = row_ref.first_child() {
                    row_ref.remove(&child);
                }
                pictures_ref.borrow_mut().clear();
                let active_ids: HashSet<u64> = ordered.iter().map(|client| client.id).collect();
                textures_ref
                    .borrow_mut()
                    .retain(|id, _| active_ids.contains(id));
                let height = width * 47 / 100;
                row_ref.set_size_request(-1, -1);
                row_ref.set_margin_start(height / 6 + 8);
                row_ref.set_margin_end(height / 6 + 8);
                for (offset, slot) in slots(ordered.len(), index) {
                    let active = offset == 0;
                    let card = gtk::Overlay::new();
                    card.set_size_request(if active { width } else { width * 19 / 100 }, height);
                    row_ref.append(&card);
                    let Some(i) = slot else { continue };
                    let client = ordered[i];
                    card.add_css_class("tile");
                    card.set_overflow(gtk::Overflow::Hidden);
                    card.set_opacity([1.0, 0.86, 0.48, 0.2][offset.unsigned_abs() as usize]);
                    if active {
                        card.add_css_class("chosen");
                    }
                    let click = gtk::GestureClick::new();
                    let address = client.address.clone();
                    click.connect_released(move |_, _, _, _| {
                        invoke(&["pick", &address]);
                    });
                    card.add_controller(click);
                    let placeholder = GtkBox::new(Orientation::Vertical, 8);
                    placeholder.set_valign(gtk::Align::Center);
                    let icon = client.app.to_lowercase();
                    let icons = gtk::IconTheme::for_display(&display_ref);
                    let image = gtk::Image::from_icon_name(if icons.has_icon(&icon) {
                        &icon
                    } else {
                        "application-x-executable-symbolic"
                    });
                    image.set_pixel_size((height / 3).min(64));
                    placeholder.append(&image);
                    if active {
                        let name = Label::new(Some(&client.app));
                        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
                        name.add_css_class("heading");
                        placeholder.append(&name);
                    }
                    card.add_overlay(&placeholder);
                    let picture = Picture::new();
                    picture.set_can_shrink(true);
                    picture.set_content_fit(if active {
                        gtk::ContentFit::Contain
                    } else {
                        gtk::ContentFit::Cover
                    });
                    card.add_overlay(&picture);
                    picture.connect_paintable_notify(move |p| {
                        placeholder.set_opacity(if p.paintable().is_some() { 0.0 } else { 1.0 })
                    });
                    if let Some(texture) = textures_ref.borrow().get(&client.id) {
                        picture.set_paintable(Some(texture));
                    }
                    if active {
                        let badge = Label::new(Some(&format!(
                            "{}    /    {}     •     WS {}",
                            index + 1,
                            ordered.len(),
                            client.workspace
                        )));
                        badge.add_css_class("badge");
                        badge.set_halign(gtk::Align::Start);
                        badge.set_valign(gtk::Align::Start);
                        card.add_overlay(&badge);
                        let title = Label::new(Some(&client.title));
                        title.set_xalign(0.0);
                        title.set_valign(gtk::Align::End);
                        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
                        title.add_css_class("caption");
                        card.add_overlay(&title);
                    }
                    pictures_ref.borrow_mut().insert(client.id, picture);
                }
                *signature_ref.borrow_mut() = signature;
            }

            if manager_ref.borrow().is_none() {
                *manager_ref.borrow_mut() = CaptureManager::new().ok();
            }
            if let Some(capture) = manager_ref.borrow_mut().as_mut() {
                if capture.dispatch_pending().is_ok() {
                    let _ = capture.drain_new();
                    for id in capture.capture_ids() {
                        if !capture.is_ready(&id) {
                            continue;
                        }
                        let Some(client_id) = capture.client_id(&id) else {
                            continue;
                        };
                        if !ordered.iter().any(|client| client.id == client_id) {
                            continue;
                        }
                        let Ok(output) = capture.take_output(&id) else {
                            continue;
                        };
                        let texture = unsafe {
                            gdk::DmabufTextureBuilder::new()
                                .set_display(&display_ref)
                                .set_width(output.width)
                                .set_height(output.height)
                                .set_fourcc(output.fourcc)
                                .set_modifier(output.modifier)
                                .set_n_planes(1)
                                .set_fd(0, output.fd.as_raw_fd())
                                .set_stride(0, output.stride)
                                .set_offset(0, 0)
                                .build()
                        };
                        if let Ok(texture) = texture {
                            if let Some(picture) = pictures_ref.borrow().get(&client_id) {
                                picture.set_paintable(Some(&texture));
                            }
                            textures_ref.borrow_mut().insert(client_id, texture);
                        }
                        let _ = capture.capture_next(&id);
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    });
    app.run();
}

#[test]
fn carousel_centers_and_wraps_without_duplicates() {
    for n in 1..=16 {
        for selected in 0..n {
            let items: Vec<_> = slots(n, selected).collect();
            assert_eq!(items[items.len() / 2], (0, Some(selected)));
            let ids: HashSet<_> = items.iter().filter_map(|(_, id)| *id).collect();
            assert_eq!(ids.len(), n.min(5));
            assert!(ids.iter().all(|id| *id < n));
        }
    }
}
