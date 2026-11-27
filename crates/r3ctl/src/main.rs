//! r3ctl: a shell for r3cui's command language, over its remote control.
//!
//!     r3ctl                      a prompt, with history and completion
//!     r3ctl <command...>         one command; the reply as JSON on stdout, an error on stderr and a nonzero exit
//!     r3ctl run file.steps       a steps file, line by line
//!     r3ctl connect <host> <key> remember the remote
//!
//! `help` lists the commands. `R3CTL_HOST` and `R3CTL_KEY` override what `connect` saved.

mod client;
mod config;
mod repl;
mod shell;

use shell::{Mode, Shell};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime");
    let result = if args.is_empty() {
        repl::run(&runtime)
    } else {
        runtime.block_on(Shell::new(Mode::OneShot).line(&args.join(" "))).map(|_| ())
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e:#}");
            ExitCode::FAILURE
        }
    }
}
