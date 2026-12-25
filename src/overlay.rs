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
        let root = GtkBox::new(Orientation::Vertical, 14);
        root.set_margin_top(20);
        root.set_margin_bottom(20);
        root.set_margin_start(24);
        root.set_margin_end(24);
        win.add_css_class("switcher");
        win.add_css_class(&std::env::var("HYPR_SWITCH_DESIGN").unwrap_or_else(|_| "lithic".into()));
        let header = GtkBox::new(Orientation::Horizontal, 12);
        let title = Label::new(Some("Chuyển cửa sổ"));
        title.add_css_class("heading");
        title.set_hexpand(true);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.set_max_width_chars(24);
        title.set_xalign(0.0);
        header.append(&title);
        let count = Label::new(None);
        header.append(&count);
        root.append(&header);
        let row = GtkBox::new(Orientation::Horizontal, 12);
        root.append(&row);
        let hint = Label::new(Some("Tab để chọn tiếp     Thả Alt để chuyển"));
        hint.add_css_class("hint");
        root.append(&hint);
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
            let start = index.saturating_sub(1).min(ordered.len().saturating_sub(3));
            let visible = &ordered[start..ordered.len().min(start + 3)];
            let signature = format!(
                "{selected}|{:?}",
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
                if let Some(client) = ordered.get(index) {
                    title.set_text(&client.app);
                    count.set_text(&format!("{} / {}", index + 1, ordered.len()));
                }
                for client in visible {
                    let card = GtkBox::new(Orientation::Vertical, 8);
                    card.add_css_class("tile");
                    let active = client.address == selected;
                    if active {
                        card.add_css_class("chosen");
                    }
                    let heading = Label::new(Some(&format!(
                        "Không gian {}{}",
                        client.workspace,
                        if active { "    ✓" } else { "" }
                    )));
                    heading.set_xalign(0.0);
                    heading.add_css_class("workspace");
                    card.append(&heading);
                    // A texture's native resolution must not set the window's natural size.
                    let frame = gtk::Overlay::new();
                    let placeholder = Label::new(Some(&client.app));
                    placeholder.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    placeholder.set_max_width_chars(18);
                    placeholder.set_size_request(220, 136);
                    frame.set_child(Some(&placeholder));
                    let picture = Picture::new();
                    picture.set_can_shrink(true);
                    picture.set_content_fit(gtk::ContentFit::Contain);
                    frame.add_overlay(&picture);
                    picture.connect_paintable_notify(move |p| {
                        placeholder.set_opacity(if p.paintable().is_some() { 0.0 } else { 1.0 })
                    });
                    if let Some(texture) = textures_ref.borrow().get(&client.id) {
                        picture.set_paintable(Some(texture));
                    }
                    card.append(&frame);
                    let label = Label::new(Some(&client.title));
                    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    label.set_max_width_chars(18);
                    label.set_xalign(0.0);
                    card.append(&label);
                    row_ref.append(&card);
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
