use std::fmt;
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl fmt::Display for Error {
  fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
    f.write_str(&self.0)
  }
}

impl From<std::io::Error> for Error {
  fn from(error: std::io::Error) -> Self {
    Error(error.to_string())
  }
}

pub type Result<T> = std::result::Result<T, Error>;

/// One external program invocation. Arguments are passed directly, never through a shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
  pub program: String,
  pub args: Vec<String>,
  pub stdin: Option<String>,
  pub timeout: Duration,
  pub c_locale: bool,
}

impl Call {
  pub fn new<S: AsRef<str>>(program: &str, args: &[S], timeout: Duration) -> Self {
    Call {
      program: program.into(),
      args: args.iter().map(|arg| arg.as_ref().to_string()).collect(),
      stdin: None,
      timeout,
      c_locale: false,
    }
  }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Output {
  pub success: bool,
  pub stdout: String,
  pub stderr: String,
}

pub trait Runner {
  /// Runs a program to completion and captures its output.
  fn run(&mut self, call: &Call) -> Result<Output>;
  /// Starts a program in its own process group without waiting for it.
  fn spawn(&mut self, program: &str, args: &[String]) -> Result<()>;
}

pub struct System;

impl Runner for System {
  fn run(&mut self, call: &Call) -> Result<Output> {
    let mut command = Command::new(&call.program);
    command
      .args(&call.args)
      .stdout(Stdio::piped())
      .stderr(Stdio::piped());
    command.stdin(if call.stdin.is_some() {
      Stdio::piped()
    } else {
      Stdio::null()
    });
    if call.c_locale {
      command.env("LC_ALL", "C");
    }
    let mut child = command
      .spawn()
      .map_err(|error| Error(format!("{}: {error}", call.program)))?;
    let readers = [
      collect(
        child
          .stdout
          .take()
          .map(|p| Box::new(p) as Box<dyn Read + Send>),
      ),
      collect(
        child
          .stderr
          .take()
          .map(|p| Box::new(p) as Box<dyn Read + Send>),
      ),
    ];
    if let (Some(input), Some(mut pipe)) = (&call.stdin, child.stdin.take()) {
      pipe.write_all(input.as_bytes())?;
    }
    let deadline = Instant::now() + call.timeout;
    let status = loop {
      if let Some(status) = child.try_wait()? {
        break status;
      }
      if Instant::now() >= deadline {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Error(format!("{} timed out.", call.program)));
      }
      thread::sleep(Duration::from_millis(2));
    };
    let [stdout, stderr] = readers.map(|reader| reader.join().unwrap_or_default());
    Ok(Output {
      success: status.success(),
      stdout,
      stderr,
    })
  }

  fn spawn(&mut self, program: &str, args: &[String]) -> Result<()> {
    Command::new(program)
      .args(args)
      .stdin(Stdio::null())
      .stdout(Stdio::null())
      .stderr(Stdio::null())
      .process_group(0)
      .spawn()
      .map_err(|error| Error(format!("{program}: {error}")))?;
    Ok(())
  }
}

fn collect(pipe: Option<Box<dyn Read + Send>>) -> thread::JoinHandle<String> {
  thread::spawn(move || {
    let mut bytes = Vec::new();
    if let Some(mut pipe) = pipe {
      let _ = pipe.read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).into_owned()
  })
}
