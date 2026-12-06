use std::process::ExitCode;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use hlb::cmd::System;
use hlb::wifi::{Target, connect_new};

const CSS: &str = "
window { background: #1e1e2e; color: #cdd6f4; }
.root { padding: 24px; }
.icon { color: #89b4fa; font: 30px 'JetBrainsMono Nerd Font'; margin-right: 14px; }
.title { color: #cdd6f4; font: bold 18px 'JetBrainsMono Nerd Font'; }
.subtitle { color: #a6adc8; font: 11px 'JetBrainsMono Nerd Font'; }
.network { background: #313244; border-radius: 10px; padding: 12px; margin: 18px 0 12px; }
.network-name { color: #a6e3a1; font: bold 13px 'JetBrainsMono Nerd Font'; }
entry { background: #313244; color: #cdd6f4; border: 1px solid #45475a;
  border-radius: 8px; padding: 10px; font: 12px 'JetBrainsMono Nerd Font'; }
entry:focus-within { border-color: #89b4fa; }
checkbutton { color: #bac2de; font: 11px 'JetBrainsMono Nerd Font'; margin-top: 8px; }
.error { color: #f38ba8; font: 10px 'JetBrainsMono Nerd Font'; margin-top: 8px; }
button { background: #313244; color: #cdd6f4; border-radius: 8px; padding: 8px 16px;
  font: 11px 'JetBrainsMono Nerd Font'; margin-top: 16px; }
button:hover { background: #45475a; }
.connect { background: #89b4fa; color: #1e1e2e; font-weight: bold; margin-left: 8px; }
.connect:hover { background: #b4befe; }
";

fn label(text: &str, class: &str) -> gtk::Label {
  let label = gtk::Label::builder()
    .label(text)
    .xalign(0.0)
    .css_classes([class])
    .build();
  label.set_ellipsize(gtk::pango::EllipsizeMode::End);
  label
}

fn build(app: &gtk::Application, target: Target) {
  let secured = target.secured();
  // Hyprland floats and centers this window by its title.
  let window = gtk::ApplicationWindow::builder()
    .application(app)
    .title("Wi-Fi authentication")
    .default_width(430)
    .default_height(if secured { 300 } else { 230 })
    .resizable(false)
    .build();
  let root = gtk::Box::builder()
    .orientation(gtk::Orientation::Vertical)
    .css_classes(["root"])
    .build();
  window.set_child(Some(&root));

  let heading = gtk::Box::new(gtk::Orientation::Horizontal, 0);
  heading.append(&label("󰤨", "icon"));
  let copy = gtk::Box::new(gtk::Orientation::Vertical, 3);
  copy.append(&label("Join Wi-Fi network", "title"));
  copy.append(&label(
    "Enter the network password to continue.",
    "subtitle",
  ));
  heading.append(&copy);
  root.append(&heading);

  let network = gtk::Box::builder().css_classes(["network"]).build();
  network.append(&gtk::Label::new(Some("󰤨  ")));
  let name = label(&target.ssid, "network-name");
  name.set_hexpand(true);
  network.append(&name);
  root.append(&network);

  let password = gtk::Entry::builder()
    .placeholder_text("Password")
    .visibility(false)
    .activates_default(true)
    .visible(secured)
    .build();
  root.append(&password);
  let show = gtk::CheckButton::builder()
    .label("Show password")
    .visible(secured)
    .build();
  show.connect_toggled(glib::clone!(
    #[weak]
    password,
    move |show| password.set_visibility(show.is_active())
  ));
  root.append(&show);
  let error = label("", "error");
  root.append(&error);

  let actions = gtk::Box::builder()
    .halign(gtk::Align::End)
    .valign(gtk::Align::End)
    .vexpand(true)
    .build();
  let cancel = gtk::Button::with_label("Cancel");
  cancel.connect_clicked(glib::clone!(
    #[weak]
    window,
    move |_| window.close()
  ));
  actions.append(&cancel);
  let submit = gtk::Button::builder()
    .label("Connect")
    .css_classes(["connect"])
    .build();
  actions.append(&submit);
  root.append(&actions);
  window.set_default_widget(Some(&submit));

  let keys = gtk::EventControllerKey::new();
  keys.connect_key_pressed(glib::clone!(
    #[weak]
    window,
    #[upgrade_or]
    glib::Propagation::Proceed,
    move |_, key, _, _| {
      if key == gdk::Key::Escape {
        window.close();
        return glib::Propagation::Stop;
      }
      glib::Propagation::Proceed
    }
  ));
  window.add_controller(keys);

  submit.connect_clicked(glib::clone!(
    #[weak]
    window,
    #[weak]
    password,
    #[weak]
    error,
    move |submit| {
      let text = password.text().to_string();
      if secured && text.is_empty() {
        error.set_text("Enter the network password.");
        password.grab_focus();
        return;
      }
      error.set_text("Connecting…");
      submit.set_sensitive(false);
      let target = target.clone();
      let task = gio::spawn_blocking(move || {
        connect_new(&mut System, &target, secured.then_some(text.as_str()))
      });
      glib::spawn_future_local(glib::clone!(
        #[weak]
        submit,
        async move {
          match task.await {
            Ok(Ok(())) => window.close(),
            result => {
              let message = match result {
                Ok(Err(failure)) => failure.0,
                _ => "Connection failed.".into(),
              };
              let last = message.lines().last().unwrap_or("Connection failed.");
              error.set_text(&last.chars().take(80).collect::<String>());
              submit.set_sensitive(true);
              password.grab_focus();
            }
          }
        }
      ));
    }
  ));

  window.present();
  if secured {
    password.grab_focus();
  }
}

fn main() -> ExitCode {
  let args: Vec<String> = std::env::args().collect();
  let [_, token] = args.as_slice() else {
    eprintln!("Usage: hlb-wifi-prompt TOKEN");
    return ExitCode::from(2);
  };
  let target = match Target::from_token(token) {
    Ok(target) => target,
    Err(error) => {
      eprintln!("{error}");
      return ExitCode::from(2);
    }
  };
  let app = gtk::Application::new(
    Some("dev.hyprlandbattery.WifiPrompt"),
    gio::ApplicationFlags::NON_UNIQUE,
  );
  app.connect_startup(|_| {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    let display = gdk::Display::default().expect("no display");
    gtk::style_context_add_provider_for_display(
      &display,
      &provider,
      gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
  });
  app.connect_activate(move |app| build(app, target.clone()));
  // GApplication must not see the token as one of its own arguments.
  let status = app.run_with_args::<&str>(&[]);
  if status == glib::ExitCode::SUCCESS {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  }
}
