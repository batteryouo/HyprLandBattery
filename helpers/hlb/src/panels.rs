use std::collections::HashSet;
use std::fs::File;
use std::time::Duration;

use crate::Desktop;
use crate::cmd::{Call, Error, Result, Runner};

pub const PANELS: [&str; 3] = ["calendar-panel", "wifi-panel", "quicksettings"];

/// An EWW variable value: booleans are sent as JSON, text verbatim.
pub enum Value<'a> {
  Bool(bool),
  Text(&'a str),
}

impl<R: Runner> Desktop<R> {
  pub fn eww(&mut self, args: &[&str]) -> Result<String> {
    let mut all = vec!["--config", self.eww_config.as_str()];
    all.extend_from_slice(args);
    let call = Call::new("eww", &all, Duration::from_secs(4));
    let output = self.runner.run(&call)?;
    if !output.success {
      return Err(Error(or(output.stderr.trim(), "EWW did not respond.")));
    }
    Ok(output.stdout.trim().to_string())
  }

  pub fn update(&mut self, values: &[(&str, Value)]) -> Result<String> {
    let assignments: Vec<String> = values
      .iter()
      .map(|(key, value)| match value {
        Value::Bool(flag) => format!("{key}={flag}"),
        Value::Text(text) => format!("{key}={text}"),
      })
      .collect();
    let mut args = vec!["update"];
    args.extend(assignments.iter().map(String::as_str));
    self.eww(&args)
  }

  fn active_windows(&mut self) -> Result<HashSet<String>> {
    if self.eww(&["ping"])? != "pong" {
      return Err(Error(
        "EWW returned an empty response. Restart the EWW daemon.".into(),
      ));
    }
    let windows = self.eww(&["active-windows"])?;
    Ok(
      windows
        .lines()
        .map(|line| line.split(':').next().unwrap_or("").to_string())
        .collect(),
    )
  }

  fn focused_screen(&mut self) -> String {
    let call = Call::new("hyprctl", &["monitors", "-j"], Duration::from_secs(2));
    let Ok(output) = self.runner.run(&call) else {
      return "0".into();
    };
    let monitors: serde_json::Value = serde_json::from_str(&output.stdout).unwrap_or_default();
    // EWW matches GDK monitor indexes, not Hyprland connector names.
    monitors
      .as_array()
      .and_then(|list| list.iter().position(|monitor| monitor["focused"] == true))
      .map_or_else(|| "0".into(), |index| index.to_string())
  }

  fn close(&mut self, name: &str, active: &HashSet<String>) -> Result<()> {
    match name {
      "wifi-panel" => self.update(&[("wifi_open", Value::Bool(false))])?,
      "calendar-panel" => self.update(&[("calendar_open", Value::Bool(false))])?,
      _ => String::new(),
    };
    if active.contains(name) {
      self.eww(&["close", name])?;
    }
    Ok(())
  }

  fn open_panel(&mut self, name: &str, screen: &str) -> Result<()> {
    self.eww(&["open", name, "--screen", screen])?;
    match name {
      "wifi-panel" => self.update(&[("wifi_open", Value::Bool(true))])?,
      "calendar-panel" => self.update(&[("calendar_open", Value::Bool(true))])?,
      _ => String::new(),
    };
    Ok(())
  }

  /// Opens, closes or toggles one panel; only one panel is open at a time.
  pub fn control(&mut self, action: &str, name: &str) -> Result<()> {
    let lock = File::create(self.runtime_dir.join("hyprlandbattery-panels.lock"))?;
    lock.lock()?;
    let active = match self.active_windows() {
      Ok(active) => active,
      Err(_) => {
        let call = Call::new(
          "eww",
          &["--config", &self.eww_config, "daemon"],
          Duration::from_secs(4),
        );
        if !self.runner.run(&call)?.success {
          return Err(Error("Could not start the EWW daemon.".into()));
        }
        self.active_windows()?
      }
    };
    if action == "close" || (action == "toggle" && active.contains(name)) {
      return self.close(name, &active);
    }
    for panel in PANELS {
      self.close(panel, &active)?;
    }
    if name == "wifi-panel" && self.eww(&["get", "wifi_busy"])? != "true" {
      self.update(&[("wifi_notice", Value::Text(""))])?;
    }
    let screen = self.focused_screen();
    self.open_panel(name, &screen)
  }
}

pub(crate) fn or(text: &str, fallback: &str) -> String {
  if text.is_empty() {
    fallback.into()
  } else {
    text.into()
  }
}

#[cfg(test)]
mod tests {
  use crate::fake::{desktop, eww_args, fail, ok, runtime};

  #[test]
  fn empty_ipc_response_is_not_treated_as_success() {
    let mut panels = desktop(&runtime(), |_| ok(""));
    let error = panels.active_windows().unwrap_err();
    assert!(error.0.contains("empty response"));
  }

  #[test]
  fn switch_closes_previous_panel_before_opening_next() {
    let mut panels = desktop(&runtime(), |call| match call.program.as_str() {
      "hyprctl" => ok(r#"[{"focused":true}]"#),
      _ => match eww_args(call).as_slice() {
        ["ping"] => ok("pong"),
        ["active-windows"] => ok("wifi-panel: wifi-panel"),
        _ => ok("false"),
      },
    });
    panels.control("toggle", "calendar-panel").unwrap();
    let calls: Vec<_> = panels.runner.calls.iter().map(eww_args).collect();
    let close = calls
      .iter()
      .position(|args| args == &["close", "wifi-panel"])
      .unwrap();
    let open = calls
      .iter()
      .position(|args| args == &["open", "calendar-panel", "--screen", "0"])
      .unwrap();
    assert!(close < open);
  }

  #[test]
  fn toggle_open_panel_only_closes_it() {
    let mut panels = desktop(&runtime(), |call| match eww_args(call).as_slice() {
      ["ping"] => ok("pong"),
      ["active-windows"] => ok("wifi-panel: wifi-panel"),
      _ => ok(""),
    });
    panels.control("toggle", "wifi-panel").unwrap();
    let calls: Vec<_> = panels.runner.calls.iter().map(eww_args).collect();
    assert!(calls.contains(&vec!["update", "wifi_open=false"]));
    assert!(calls.contains(&vec!["close", "wifi-panel"]));
    assert!(!calls.iter().any(|args| args[0] == "open"));
  }

  #[test]
  fn unreachable_daemon_is_started_once_then_retried() {
    let mut started = false;
    let mut panels = desktop(&runtime(), move |call| match eww_args(call).as_slice() {
      ["daemon"] => {
        started = true;
        ok("")
      }
      ["ping"] if !started => fail("connection refused"),
      ["ping"] => ok("pong"),
      _ => ok(""),
    });
    panels.control("close", "quicksettings").unwrap();
    let daemons = panels
      .runner
      .calls
      .iter()
      .filter(|call| eww_args(call) == ["daemon"])
      .count();
    assert_eq!(daemons, 1);
  }
}
