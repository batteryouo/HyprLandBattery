pub mod cmd;
pub mod launcher;
pub mod panels;
pub mod wifi;

use std::env;
use std::path::PathBuf;

use cmd::{Error, Result, Runner};

/// Shared context for the desktop panel helpers.
pub struct Desktop<R: Runner> {
  pub runner: R,
  pub eww_config: String,
  pub runtime_dir: PathBuf,
  /// Executable that asks for a Wi-Fi password; receives the network token as its only argument.
  pub prompt: String,
}

impl Desktop<cmd::System> {
  pub fn from_env() -> Result<Self> {
    let runtime_dir = env::var_os("XDG_RUNTIME_DIR")
      .map(PathBuf::from)
      .ok_or_else(|| Error("XDG_RUNTIME_DIR is not set.".into()))?;
    let config_home = env::var_os("XDG_CONFIG_HOME")
      .map(PathBuf::from)
      .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
      .ok_or_else(|| Error("HOME is not set.".into()))?;
    let eww = config_home.join("eww");
    // The EWW daemon is addressed by its resolved config path.
    let eww = eww.canonicalize().unwrap_or(eww);
    let prompt = env::current_exe()?.with_file_name("hlb-wifi-prompt");
    Ok(Desktop {
      runner: cmd::System,
      eww_config: eww.to_string_lossy().into_owned(),
      runtime_dir,
      prompt: prompt.to_string_lossy().into_owned(),
    })
  }
}

#[cfg(test)]
pub(crate) mod fake {
  use super::*;
  use cmd::{Call, Output};

  type Handler = Box<dyn FnMut(&Call) -> Result<Output>>;

  /// Records every call and answers it from a test-provided handler.
  pub struct Fake {
    pub calls: Vec<Call>,
    pub spawned: Vec<(String, Vec<String>)>,
    handler: Handler,
  }

  impl Runner for Fake {
    fn run(&mut self, call: &Call) -> Result<Output> {
      self.calls.push(call.clone());
      (self.handler)(call)
    }
    fn spawn(&mut self, program: &str, args: &[String]) -> Result<()> {
      self.spawned.push((program.into(), args.to_vec()));
      Ok(())
    }
  }

  pub fn ok(stdout: &str) -> Result<Output> {
    Ok(Output {
      success: true,
      stdout: stdout.into(),
      stderr: String::new(),
    })
  }

  pub fn fail(stderr: &str) -> Result<Output> {
    Ok(Output {
      success: false,
      stdout: String::new(),
      stderr: stderr.into(),
    })
  }

  /// EWW subcommand without the leading `--config DIR`.
  pub fn eww_args(call: &Call) -> Vec<&str> {
    call.args.iter().skip(2).map(String::as_str).collect()
  }

  pub fn desktop(
    runtime: &std::path::Path,
    handler: impl FnMut(&Call) -> Result<Output> + 'static,
  ) -> Desktop<Fake> {
    Desktop {
      runner: Fake {
        calls: Vec::new(),
        spawned: Vec::new(),
        handler: Box::new(handler),
      },
      eww_config: "/eww".into(),
      runtime_dir: runtime.into(),
      prompt: "/bin/hlb-wifi-prompt".into(),
    }
  }

  pub fn runtime() -> PathBuf {
    let dir = env::temp_dir().join(format!(
      "hlb-test-{}-{:?}",
      std::process::id(),
      std::thread::current().id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
  }
}
