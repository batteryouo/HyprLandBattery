use std::collections::HashMap;
use std::fs::{File, TryLockError};
use std::time::Duration;

use serde_json::{Value as Json, json};

use crate::Desktop;
use crate::cmd::{Call, Error, Result, Runner};
use crate::panels::{Value, or};

const NMCLI_TIMEOUT: Duration = Duration::from_secs(6);
const FAILED: &str = "The operation failed. Try again or open Network settings.";

/// Splits one line of `nmcli -t` output on unescaped colons.
pub fn fields(line: &str) -> Vec<String> {
  let (mut values, mut field, mut escaped) = (Vec::new(), String::new(), false);
  for char in line.chars() {
    if escaped {
      field.push(char);
      escaped = false;
    } else if char == '\\' {
      escaped = true;
    } else if char == ':' {
      values.push(std::mem::take(&mut field));
    } else {
      field.push(char);
    }
  }
  if escaped {
    field.push('\\');
  }
  values.push(field);
  values
}

/// Shell-safe handle for one access point, passed through EWW to `wifi connect`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
  pub device: String,
  pub bssid: String,
  pub uuid: String,
  pub ssid: String,
  pub security: String,
}

impl Target {
  pub fn token(&self) -> String {
    let parts = [
      &self.device,
      &self.bssid,
      &self.uuid,
      &self.ssid,
      &self.security,
    ];
    base64_encode(json!(parts).to_string().as_bytes())
  }

  pub fn from_token(token: &str) -> Result<Self> {
    let invalid = || Error("Invalid network token.".into());
    let bytes = base64_decode(token).ok_or_else(invalid)?;
    let parts: Vec<String> = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    let [device, bssid, uuid, ssid, security] =
      <[String; 5]>::try_from(parts).map_err(|_| invalid())?;
    Ok(Target {
      device,
      bssid,
      uuid,
      ssid,
      security,
    })
  }

  pub fn secured(&self) -> bool {
    !self.security.is_empty() && self.security != "--"
  }
}

#[derive(Debug, Clone)]
pub struct Network {
  pub ssid: String,
  pub signal: u32,
  pub active: bool,
  pub saved: bool,
  pub token: String,
  kind: &'static str,
}

impl Network {
  fn to_json(&self) -> Json {
    let icon = match self.signal {
      70.. => "󰤨",
      40.. => "󰤥",
      _ => "󰤟",
    };
    let action = if self.active {
      "Connected"
    } else if self.saved {
      "Connect"
    } else {
      "Set up"
    };
    json!({
      "ssid": self.ssid, "signal": self.signal, "active": self.active, "saved": self.saved,
      "icon": icon, "detail": format!("{}  ·  {}%", self.kind, self.signal),
      "action": action, "token": self.token,
    })
  }
}

/// Parses `IN-USE,SSID,BSSID,SIGNAL,SECURITY` rows into at most six networks, best first.
pub fn network_rows(output: &str, device: &str, saved: &HashMap<String, String>) -> Vec<Network> {
  let mut networks: HashMap<String, Network> = HashMap::new();
  for line in output.lines() {
    let Ok([in_use, ssid, bssid, signal, security]) = <[String; 5]>::try_from(fields(line)) else {
      continue;
    };
    let Ok(signal) = signal.parse::<u32>() else {
      continue;
    };
    if ssid.is_empty() {
      continue;
    }
    let active = in_use == "*";
    let uuid = saved.get(&ssid).cloned().unwrap_or_default();
    let target = Target {
      device: device.into(),
      bssid,
      uuid,
      ssid: ssid.clone(),
      security,
    };
    let kind = if active {
      "Connected"
    } else if !target.uuid.is_empty() {
      "Saved"
    } else if target.secured() {
      "Secured"
    } else {
      "Open"
    };
    let network = Network {
      saved: !target.uuid.is_empty(),
      token: target.token(),
      ssid,
      signal,
      active,
      kind,
    };
    // Keep the connected AP, otherwise the strongest AP for each SSID.
    let better = networks
      .get(&network.ssid)
      .is_none_or(|previous| (active, signal) > (previous.active, previous.signal));
    if better {
      networks.insert(network.ssid.clone(), network);
    }
  }
  let mut rows: Vec<Network> = networks.into_values().collect();
  rows.sort_by_cached_key(|n| {
    (
      !n.active,
      !n.saved,
      std::cmp::Reverse(n.signal),
      n.ssid.to_lowercase(),
    )
  });
  rows.truncate(6);
  rows
}

/// Connects to a network that has no saved profile; the password goes over stdin.
pub fn connect_new(
  runner: &mut impl Runner,
  target: &Target,
  password: Option<&str>,
) -> Result<()> {
  let mut args = vec!["--colors", "no", "--wait", "30"];
  if password.is_some() {
    args.push("--ask");
  }
  args.extend([
    "device",
    "wifi",
    "connect",
    &target.ssid,
    "ifname",
    &target.device,
    "bssid",
    &target.bssid,
  ]);
  let mut call = Call::new("nmcli", &args, Duration::from_secs(35));
  call.c_locale = true;
  call.stdin = password.map(|password| format!("{password}\n"));
  let output = runner.run(&call)?;
  if !output.success {
    let message = if output.stderr.trim().is_empty() {
      output.stdout.trim()
    } else {
      output.stderr.trim()
    };
    return Err(Error(or(message, "Connection failed.")));
  }
  Ok(())
}

impl<R: Runner> Desktop<R> {
  fn nmcli(&mut self, args: &[&str], timeout: Duration) -> Result<String> {
    let mut all = vec!["--colors", "no"];
    all.extend_from_slice(args);
    let mut call = Call::new("nmcli", &all, timeout);
    call.c_locale = true;
    let output = self.runner.run(&call)?;
    if !output.success {
      return Err(Error(or(
        output.stderr.trim(),
        "NetworkManager is unavailable.",
      )));
    }
    Ok(output.stdout.trim_end_matches('\n').to_string())
  }

  /// Maps each saved Wi-Fi SSID to its profile UUID (profile names may differ from SSIDs).
  fn saved_networks(&mut self) -> Result<HashMap<String, String>> {
    let uuids: Vec<String> = self
      .nmcli(
        &["-t", "-f", "UUID,TYPE", "connection", "show"],
        NMCLI_TIMEOUT,
      )?
      .lines()
      .map(fields)
      .filter(|row| row.len() == 2 && row[1] == "802-11-wireless")
      .map(|row| row[0].clone())
      .collect();
    let mut saved = HashMap::new();
    if uuids.is_empty() {
      return Ok(saved);
    }
    let mut args = vec![
      "-t",
      "-f",
      "connection.uuid,802-11-wireless.ssid",
      "connection",
      "show",
    ];
    for uuid in &uuids {
      args.extend(["uuid", uuid]);
    }
    if let Ok(output) = self.nmcli(&args, NMCLI_TIMEOUT) {
      // Multi-profile terse output is `key:value` lines with unescaped values.
      let mut uuid = "";
      for line in output.lines() {
        match line.split_once(':') {
          Some(("connection.uuid", value)) => uuid = value,
          Some(("802-11-wireless.ssid", ssid)) if !uuid.is_empty() => {
            saved
              .entry(ssid.to_string())
              .or_insert_with(|| uuid.to_string());
          }
          _ => {}
        }
      }
      return Ok(saved);
    }
    // A profile removed between the two calls fails the batch; look the rest up one by one.
    for uuid in uuids {
      let args = [
        "-g",
        "802-11-wireless.ssid",
        "connection",
        "show",
        "uuid",
        &uuid,
      ];
      if let Ok(ssid) = self.nmcli(&args, NMCLI_TIMEOUT) {
        let ssid = fields(&ssid).swap_remove(0);
        saved.entry(ssid).or_insert(uuid);
      }
    }
    Ok(saved)
  }

  /// Current Wi-Fi state as the JSON object the EWW panel renders.
  pub fn wifi_status(&mut self) -> Json {
    let mut state = json!({
      "available": false, "enabled": false, "connected": false,
      "title": "Wi-Fi unavailable", "detail": "No wireless adapter found.",
      "networks": [], "empty": "No wireless adapter found.",
    });
    if self.read_status(&mut state).is_err() {
      merge(
        &mut state,
        json!({
          "available": false, "title": "NetworkManager unavailable",
          "detail": "Check that the NetworkManager service is running.",
          "empty": "Unable to read wireless networks.",
        }),
      );
    }
    state
  }

  fn read_status(&mut self, state: &mut Json) -> Result<()> {
    let devices: Vec<Vec<String>> = self
      .nmcli(
        &["-t", "-f", "DEVICE,TYPE,STATE", "device", "status"],
        NMCLI_TIMEOUT,
      )?
      .lines()
      .map(fields)
      .filter(|row| row.len() == 3 && row[1] == "wifi")
      .collect();
    let Some(device) = devices
      .iter()
      .find(|row| row[2] == "connected")
      .or(devices.first())
    else {
      return Ok(());
    };
    let device = device[0].clone();
    let enabled = self.nmcli(&["radio", "wifi"], NMCLI_TIMEOUT)? == "enabled";
    merge(state, json!({ "available": true, "enabled": enabled }));
    if !enabled {
      merge(
        state,
        json!({
          "title": "Wi-Fi is off", "detail": "Turn on Wi-Fi to see nearby networks.",
          "empty": "Wireless networking is turned off.",
        }),
      );
      return Ok(());
    }
    let list = self.nmcli(
      &[
        "-t",
        "-f",
        "IN-USE,SSID,BSSID,SIGNAL,SECURITY",
        "device",
        "wifi",
        "list",
        "--rescan",
        "no",
        "ifname",
        &device,
      ],
      NMCLI_TIMEOUT,
    )?;
    let rows = network_rows(&list, &device, &self.saved_networks()?);
    let connected = rows.iter().find(|row| row.active);
    merge(
      state,
      json!({
        "networks": rows.iter().map(Network::to_json).collect::<Vec<_>>(),
        "connected": connected.is_some(),
        "title": connected.map_or("Not connected", |row| &row.ssid),
        "detail": connected.map_or_else(
          || "Choose a saved network to connect.".to_string(),
          |row| format!("Connected  ·  Signal {}%", row.signal),
        ),
        "empty": "No networks found. Try scanning again.",
      }),
    );
    Ok(())
  }

  /// Runs one Wi-Fi action; a second action while one is running is ignored.
  pub fn wifi_action(&mut self, name: &str, argument: &str) -> Result<()> {
    let lock = File::create(self.runtime_dir.join("hyprlandbattery-wifi.lock"))?;
    match lock.try_lock() {
      Ok(()) => {}
      Err(TryLockError::WouldBlock) => return Ok(()),
      Err(TryLockError::Error(error)) => return Err(error.into()),
    }
    self.update(&[
      ("wifi_busy", Value::Bool(true)),
      ("wifi_notice", Value::Text("")),
    ])?;
    let result = self.run_action(name, argument);
    let notice = match result {
      Ok(()) => Ok(String::new()),
      Err(_) => self.update(&[("wifi_notice", Value::Text(FAILED))]),
    };
    let busy = self.update(&[("wifi_busy", Value::Bool(false))]);
    let poll = self.eww(&["poll", "wifi_state"]);
    notice.and(busy).and(poll).map(drop)
  }

  fn run_action(&mut self, name: &str, argument: &str) -> Result<()> {
    let notice = |desktop: &mut Self, text| {
      desktop
        .update(&[("wifi_notice", Value::Text(text))])
        .map(drop)
    };
    match name {
      "scan" => {
        notice(self, "Scanning for nearby networks…")?;
        self.nmcli(
          &["--wait", "10", "device", "wifi", "list", "--rescan", "yes"],
          Duration::from_secs(12),
        )?;
        notice(self, "Scan complete.")
      }
      "toggle" => {
        let enabled = self.nmcli(&["radio", "wifi"], NMCLI_TIMEOUT)? == "enabled";
        self
          .nmcli(
            &["radio", "wifi", if enabled { "off" } else { "on" }],
            NMCLI_TIMEOUT,
          )
          .map(drop)
      }
      "connect" => {
        let target = Target::from_token(argument)?;
        let timeout = Duration::from_secs(28);
        if target.uuid.is_empty() && target.secured() {
          self.control("close", "wifi-panel")?;
          let prompt = self.prompt.clone();
          return self.runner.spawn(&prompt, &[argument.to_string()]);
        }
        notice(self, "Connecting…")?;
        if target.uuid.is_empty() {
          let args = ["--wait", "25", "device", "wifi", "connect", &target.ssid];
          let args = [
            &args[..],
            &["ifname", &target.device, "bssid", &target.bssid],
          ]
          .concat();
          self.nmcli(&args, timeout)?;
        } else {
          let args = ["--wait", "25", "connection", "up", "uuid", &target.uuid];
          let args = [&args[..], &["ifname", &target.device, "ap", &target.bssid]].concat();
          self.nmcli(&args, timeout)?;
        }
        notice(self, "Connected.")
      }
      "settings" => {
        self.control("close", "wifi-panel")?;
        self.runner.spawn("nm-connection-editor", &[])
      }
      _ => Err(Error("Unknown Wi-Fi action.".into())),
    }
  }
}

fn merge(state: &mut Json, values: Json) {
  if let (Some(state), Json::Object(values)) = (state.as_object_mut(), values) {
    state.extend(values);
  }
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64_encode(bytes: &[u8]) -> String {
  let mut out = String::new();
  for chunk in bytes.chunks(3) {
    let n = chunk
      .iter()
      .enumerate()
      .fold(0u32, |n, (i, &byte)| n | (byte as u32) << (16 - 8 * i));
    for i in 0..4 {
      if i <= chunk.len() {
        out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
      } else {
        out.push('=');
      }
    }
  }
  out
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
  let (mut out, mut bits, mut count) = (Vec::new(), 0u32, 0);
  for byte in text.trim_end_matches('=').bytes() {
    bits = bits << 6 | ALPHABET.iter().position(|&c| c == byte)? as u32;
    count += 6;
    if count >= 8 {
      count -= 8;
      out.push((bits >> count) as u8);
    }
  }
  Some(out)
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::fake::{desktop, eww_args, fail, ok, runtime};

  fn target(uuid: &str, ssid: &str, security: &str) -> Target {
    Target {
      device: "wlan0".into(),
      bssid: "AA:BB".into(),
      uuid: uuid.into(),
      ssid: ssid.into(),
      security: security.into(),
    }
  }

  fn nmcli_args(call: &Call) -> Vec<&str> {
    call.args.iter().skip(2).map(String::as_str).collect()
  }

  #[test]
  fn nmcli_escaped_fields() {
    assert_eq!(
      fields(r"*:Office\: East\\West:80:WPA2"),
      ["*", "Office: East\\West", "80", "WPA2"]
    );
  }

  #[test]
  fn token_round_trips_any_ssid_through_a_shell_safe_alphabet() {
    let target = target("", "O'Brien $(touch /tmp/not-executed) 電池", "WPA2");
    let token = target.token();
    assert!(
      token
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_=".contains(&b))
    );
    assert_eq!(Target::from_token(&token).unwrap(), target);
    assert!(Target::from_token("not base64!").is_err());
  }

  #[test]
  fn active_ap_wins_and_saved_networks_sort_first() {
    let saved = HashMap::from([
      ("Home".into(), "home-uuid".into()),
      ("Work".into(), "work-uuid".into()),
    ]);
    let rows = network_rows(
      "*:Home:AA\\:01:30:WPA2\n:Home:AA\\:02:95:WPA2\n:Guest:BB\\:01:90:--\n:Work:CC\\:01:50:WPA2\n",
      "wlan0",
      &saved,
    );
    let names: Vec<_> = rows.iter().map(|row| row.ssid.as_str()).collect();
    assert_eq!(names, ["Home", "Work", "Guest"]);
    assert_eq!(rows[0].signal, 30);
    assert!(rows[0].active);
    assert_eq!(rows[2].to_json()["action"], "Set up");
  }

  #[test]
  fn saved_profiles_are_read_in_one_batch_using_ssid_not_profile_name() {
    let mut wifi = desktop(&runtime(), |call| match nmcli_args(call).as_slice() {
      ["-t", "-f", "UUID,TYPE", ..] => {
        ok("wifi-uuid:802-11-wireless\nvpn-uuid:vpn\nlab-uuid:802-11-wireless")
      }
      [.., "uuid", "wifi-uuid", "uuid", "lab-uuid"] => ok(
        "connection.uuid:wifi-uuid\n802-11-wireless.ssid:Office: East\\\n\nconnection.uuid:lab-uuid\n802-11-wireless.ssid:Lab",
      ),
      _ => fail("unexpected"),
    });
    let saved = wifi.saved_networks().unwrap();
    assert_eq!(saved["Office: East\\"], "wifi-uuid");
    assert_eq!(saved["Lab"], "lab-uuid");
    assert_eq!(wifi.runner.calls.len(), 2);
  }

  #[test]
  fn failed_batch_falls_back_to_one_lookup_per_profile() {
    let mut wifi = desktop(&runtime(), |call| match nmcli_args(call).as_slice() {
      ["-t", "-f", "UUID,TYPE", ..] => ok("gone-uuid:802-11-wireless\nhome-uuid:802-11-wireless"),
      ["-g", .., "home-uuid"] => ok(r"Home\: 2"),
      _ => fail("no such connection profile"),
    });
    assert_eq!(
      wifi.saved_networks().unwrap(),
      HashMap::from([("Home: 2".into(), "home-uuid".into())])
    );
  }

  #[test]
  fn radio_off_does_not_query_or_scan_access_points() {
    let mut wifi = desktop(&runtime(), |call| match nmcli_args(call).as_slice() {
      [.., "device", "status"] => ok("wlan0:wifi:disconnected"),
      ["radio", "wifi"] => ok("disabled"),
      _ => fail("unexpected"),
    });
    let state = wifi.wifi_status();
    assert_eq!(state["enabled"], false);
    assert_eq!(state["networks"], json!([]));
    assert_eq!(wifi.runner.calls.len(), 2);
  }

  #[test]
  fn status_never_forces_a_scan() {
    let mut wifi = desktop(&runtime(), |call| match nmcli_args(call).as_slice() {
      [.., "device", "status"] => ok("wlan0:wifi:connected"),
      ["radio", "wifi"] => ok("enabled"),
      [.., "list", "--rescan", "no", "ifname", "wlan0"] => ok("*:Home:AA\\:BB:75:WPA2"),
      _ => ok(""),
    });
    let state = wifi.wifi_status();
    assert_eq!(state["connected"], true);
    assert_eq!(state["title"], "Home");
    assert!(
      !wifi
        .runner
        .calls
        .iter()
        .any(|call| call.args.contains(&"yes".to_string()))
    );
  }

  #[test]
  fn unavailable_service_is_a_renderable_state() {
    let mut wifi = desktop(&runtime(), |_| fail("service unavailable"));
    let state = wifi.wifi_status();
    assert_eq!(state["available"], false);
    assert_eq!(state["networks"], json!([]));
    assert!(state["title"].as_str().unwrap().contains("unavailable"));
  }

  #[test]
  fn failed_connection_clears_busy_and_reports_failure() {
    let mut wifi = desktop(&runtime(), |call| match call.program.as_str() {
      "nmcli" => fail("connection failed"),
      _ => ok(""),
    });
    wifi
      .wifi_action("connect", &target("saved-uuid", "Home", "WPA2").token())
      .unwrap();
    let up = wifi
      .runner
      .calls
      .iter()
      .find(|call| call.program == "nmcli")
      .unwrap();
    assert_eq!(
      nmcli_args(up),
      [
        "--wait",
        "25",
        "connection",
        "up",
        "uuid",
        "saved-uuid",
        "ifname",
        "wlan0",
        "ap",
        "AA:BB"
      ]
    );
    let eww: Vec<_> = wifi
      .runner
      .calls
      .iter()
      .filter(|call| call.program == "eww")
      .map(eww_args)
      .collect();
    assert!(eww.contains(&vec!["update", &format!("wifi_notice={FAILED}")]));
    assert_eq!(eww[eww.len() - 2], ["update", "wifi_busy=false"]);
    assert_eq!(eww[eww.len() - 1], ["poll", "wifi_state"]);
  }

  #[test]
  fn new_secured_network_opens_setup_for_that_ssid_without_a_shell() {
    let mut wifi = desktop(&runtime(), |call| match eww_args(call).as_slice() {
      ["ping"] => ok("pong"),
      _ => ok(""),
    });
    let token = target("", "-Office's $(not-a-command)", "WPA2").token();
    wifi.wifi_action("connect", &token).unwrap();
    assert_eq!(
      wifi.runner.spawned,
      [("/bin/hlb-wifi-prompt".to_string(), vec![token])]
    );
    assert!(!wifi.runner.calls.iter().any(|call| call.program == "nmcli"));
  }

  #[test]
  fn open_network_connects_without_a_password_dialog() {
    let mut wifi = desktop(&runtime(), |_| ok(""));
    wifi
      .wifi_action("connect", &target("", "Guest", "--").token())
      .unwrap();
    let connect = wifi
      .runner
      .calls
      .iter()
      .find(|call| call.program == "nmcli")
      .unwrap();
    assert_eq!(
      nmcli_args(connect),
      [
        "--wait", "25", "device", "wifi", "connect", "Guest", "ifname", "wlan0", "bssid", "AA:BB"
      ]
    );
    assert!(wifi.runner.spawned.is_empty());
  }

  #[test]
  fn password_is_sent_over_stdin_instead_of_arguments() {
    let mut wifi = desktop(&runtime(), |_| ok(""));
    connect_new(
      &mut wifi.runner,
      &target("", "Office", "WPA2"),
      Some("secret $(command)"),
    )
    .unwrap();
    let call = &wifi.runner.calls[0];
    assert_eq!(call.stdin.as_deref(), Some("secret $(command)\n"));
    assert!(call.args.contains(&"--ask".to_string()));
    assert!(!call.args.iter().any(|arg| arg.contains("secret")));
  }

  #[test]
  fn base64_matches_python_urlsafe_encoding() {
    assert_eq!(base64_encode(b"\xfb\xff"), "-_8=");
    assert_eq!(base64_encode(b"ab"), "YWI=");
    assert_eq!(base64_decode("YWI=").unwrap(), b"ab");
  }
}
