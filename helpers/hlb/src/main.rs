use std::io::Read;
use std::process::{Command, ExitCode};

use hlb::Desktop;
use hlb::cmd::Error;
use hlb::panels::PANELS;

const USAGE: &str = "Usage:
  hlb panel {toggle|close|today} {calendar-panel|wifi-panel|quicksettings}
  hlb wifi {status|scan|toggle|connect TOKEN|settings}
  hlb rofi-click-outside PID CURSOR_JSON < LAYERS_JSON";

fn main() -> ExitCode {
  let args: Vec<String> = std::env::args().skip(1).collect();
  let args: Vec<&str> = args.iter().map(String::as_str).collect();
  match args.as_slice() {
    ["panel", action @ ("toggle" | "close" | "today"), name] if PANELS.contains(name) => {
      panel(action, name)
    }
    ["wifi", "status"] => match Desktop::from_env() {
      Ok(mut desktop) => {
        println!("{}", desktop.wifi_status());
        ExitCode::SUCCESS
      }
      Err(error) => fail(&error),
    },
    ["wifi", action @ ("scan" | "toggle" | "settings")] => wifi(action, ""),
    ["wifi", "connect", token] => wifi("connect", token),
    ["rofi-click-outside", pid, cursor] => {
      let mut layers = String::new();
      let read = std::io::stdin().read_to_string(&mut layers).is_ok();
      let outside = read
        && pid
          .parse()
          .is_ok_and(|pid| hlb::launcher::click_outside(pid, cursor, &layers));
      if outside {
        ExitCode::SUCCESS
      } else {
        ExitCode::FAILURE
      }
    }
    _ => {
      eprintln!("{USAGE}");
      ExitCode::from(2)
    }
  }
}

fn panel(action: &str, name: &str) -> ExitCode {
  let result = Desktop::from_env().and_then(|mut desktop| desktop.control(action, name));
  let Err(error) = result else {
    return ExitCode::SUCCESS;
  };
  eprintln!("Panel operation failed: {error}");
  let _ = Command::new("notify-send")
    .args([
      "Desktop panel unavailable",
      "The panel did not respond. Check the EWW log.",
    ])
    .status();
  ExitCode::FAILURE
}

fn wifi(action: &str, argument: &str) -> ExitCode {
  match Desktop::from_env().and_then(|mut desktop| desktop.wifi_action(action, argument)) {
    Ok(()) => ExitCode::SUCCESS,
    Err(error) => fail(&error),
  }
}

fn fail(error: &Error) -> ExitCode {
  eprintln!("{error}");
  ExitCode::FAILURE
}
