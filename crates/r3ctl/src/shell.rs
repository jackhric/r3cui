//! r3ctl's side of a conversation: a few words of its own (`help`, `run`, `connect`, `quit`), and every other line
//! goes to the remote as it is. The remote's `Help` is the list of commands, so nothing here names one, but
//! `screenshot`, whose image is saved on this machine.

use crate::client::{Answer, Client};
use crate::config::{self, Target};
use anyhow::{anyhow, bail, Context};
use r3ctl::{HelpEntry, Reply, Request};
use std::path::{Path, PathBuf};

/// What this program answers itself. A remote command of the same name would be shadowed, so the remote has none.
pub const BUILTINS: &[(&str, &str, &str)] = &[
    ("help", "", "List the remote's commands."),
    ("run", "<file.steps>", "Send a steps file's lines in order, stopping at the first error."),
    ("connect", "<host> [key]", "Remember a remote and its key, and connect to it."),
    ("quit", "", "Leave (also Ctrl-D)."),
];
const SCREENSHOT: &str = "screenshot";
const LEAVE: &str = "exit";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// A person at a prompt: replies are for reading.
    Interactive,
    /// A script or an agent: the reply is JSON on stdout, anything else on stderr.
    OneShot,
}

#[derive(PartialEq, Eq)]
pub enum Next {
    Continue,
    Leave,
}

pub struct Shell {
    mode: Mode,
    target: Option<Target>,
    client: Option<Client>,
    pub help: Vec<HelpEntry>,
}

impl Shell {
    pub fn new(mode: Mode) -> Self {
        let target = config::resolve();
        if let (Err(e), Mode::Interactive) = (&target, mode) {
            eprintln!("{e}");
        }
        Self { mode, target: target.ok(), client: None, help: Vec::new() }
    }

    pub fn where_to(&self) -> Option<&str> {
        self.target.as_ref().map(|t| t.host.as_str())
    }

    async fn connect(&mut self) -> anyhow::Result<&mut Client> {
        if self.client.is_none() {
            let target = self.target.clone().ok_or_else(|| config::resolve().unwrap_err())?;
            let mut client = Client::connect(&target.host, &target.key).await?;
            if let Reply::Help { commands } = client.ask(Request::Help).await?.reply {
                self.help = commands;
            }
            self.client = Some(client);
        }
        Ok(self.client.as_mut().expect("just connected"))
    }

    /// A dropped connection is replaced at once so the next command works; the failed one is not repeated, for it may
    /// have run.
    async fn ask(&mut self, request: Request) -> anyhow::Result<Answer> {
        let lost = match self.connect().await?.ask(request).await {
            Ok(answer) => return Ok(answer),
            Err(e) => e,
        };
        self.client = None;
        if self.mode == Mode::Interactive {
            eprintln!("connection lost ({lost:#}); reconnecting");
            self.connect().await?;
            bail!("reconnected: run it again");
        }
        Err(lost)
    }

    async fn remote(&mut self, line: &str) -> anyhow::Result<()> {
        let (command, rest) = line.split_once(char::is_whitespace).map_or((line, ""), |(c, r)| (c, r.trim()));
        let (request, save_to) = if command == SCREENSHOT {
            (Request::Run { line: SCREENSHOT.into() }, Some(rest.strip_prefix("-o").unwrap_or(rest).trim()))
        } else {
            (Request::Run { line: line.into() }, None)
        };
        let answer = self.ask(request).await?;
        self.show(answer, save_to)
    }

    fn show(&self, answer: Answer, save_to: Option<&str>) -> anyhow::Result<()> {
        let one_shot = self.mode == Mode::OneShot;
        if one_shot {
            println!("{}", serde_json::to_string(&answer.reply)?);
        }
        match (answer.reply, answer.png) {
            (Reply::Error { message }, _) => bail!(message),
            (Reply::Screenshot { .. }, Some(png)) => {
                let path = save_to.filter(|p| !p.is_empty()).map_or_else(numbered, PathBuf::from);
                std::fs::write(&path, png).with_context(|| format!("writing {}", path.display()))?;
                if one_shot {
                    eprintln!("saved {}", path.display());
                } else {
                    println!("saved {}", path.display());
                }
            }
            (Reply::Data { value }, _) if !one_shot => println!("{}", serde_json::to_string_pretty(&value)?),
            _ => {}
        }
        Ok(())
    }

    fn print_help(&self) {
        let width = self.help.iter().map(|c| c.name.len() + 1 + c.args.len()).chain(BUILTINS.iter().map(|(n, a, _)| n.len() + 1 + a.len())).max().unwrap_or(0);
        let row = |name: &str, args: &str, summary: &str| println!("  {:<width$}  {summary}", format!("{name} {args}").trim_end());
        println!("In the shell:");
        BUILTINS.iter().for_each(|(n, a, s)| row(n, a, s));
        println!("{}", if self.help.is_empty() { "On the remote: not connected yet, so no list." } else { "On the remote:" });
        self.help.iter().for_each(|c| row(&c.name, &c.args, &c.summary));
    }

    async fn run_file(&mut self, path: &str) -> anyhow::Result<()> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {path}"))?;
        for (n, line) in r3ctl::script_lines(&text) {
            if self.mode == Mode::OneShot {
                eprintln!("> {line}");
            } else {
                println!("> {line}");
            }
            self.remote(line).await.map_err(|e| anyhow!("{path} line {n}: {e}"))?;
        }
        Ok(())
    }

    async fn connect_to(&mut self, host: &str, key: Option<&str>) -> anyhow::Result<()> {
        let saved = config::save(host, key)?;
        let host = config::with_port(host);
        let key = key.map(str::to_owned).or_else(|| self.target.as_ref().map(|t| t.key.clone())).ok_or_else(|| anyhow!("no key yet: r3ctl connect <host> <key>"))?;
        self.target = Some(Target { host: host.clone(), key });
        self.client = None;
        self.connect().await?;
        eprintln!("connected to {host}; saved in {}", saved.display());
        Ok(())
    }

    /// One line, a word of the shell's own or a command for the remote.
    pub async fn line(&mut self, line: &str) -> anyhow::Result<Next> {
        let line = line.trim();
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            [] => {}
            ["quit" | LEAVE] => return Ok(Next::Leave),
            ["help"] => {
                if self.help.is_empty() {
                    let _ = self.connect().await.map_err(|e| eprintln!("{e:#}"));
                }
                self.print_help();
            }
            ["run", path] => self.run_file(path).await?,
            ["run", ..] => bail!("usage: run <file.steps>"),
            ["connect", host] => self.connect_to(host, None).await?,
            ["connect", host, key] => self.connect_to(host, Some(key)).await?,
            ["connect", ..] => bail!("usage: connect <host> [key]"),
            _ => self.remote(line).await?,
        }
        Ok(Next::Continue)
    }
}

/// `r3cui-1.png`, the first that is not there yet.
fn numbered() -> PathBuf {
    (1..).map(|n| PathBuf::from(format!("r3cui-{n}.png"))).find(|p| !Path::new(p).exists()).expect("an unused number")
}
