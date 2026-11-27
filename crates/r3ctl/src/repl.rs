//! The prompt: line editing, history kept between sessions, and completion from the remote's own list.

use crate::config;
use crate::shell::{Mode, Next, Shell, BUILTINS};
use r3ctl::HelpEntry;
use rustyline::completion::{Completer, Pair};
use rustyline::error::ReadlineError;
use rustyline::highlight::Highlighter;
use rustyline::hint::Hinter;
use rustyline::history::FileHistory;
use rustyline::validate::Validator;
use rustyline::{Context, Editor, Helper};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default)]
struct Completion {
    help: Rc<RefCell<Vec<HelpEntry>>>,
}

impl Completer for Completion {
    type Candidate = Pair;

    fn complete(&self, line: &str, pos: usize, _: &Context<'_>) -> rustyline::Result<(usize, Vec<Pair>)> {
        let before = &line[..pos];
        let start = before.rfind(char::is_whitespace).map_or(0, |i| i + 1);
        let help = self.help.borrow();
        let earlier: Vec<&str> = before[..start].split_whitespace().collect();
        let options: Vec<String> = match earlier.as_slice() {
            [] => BUILTINS.iter().map(|(name, ..)| (*name).to_owned()).chain(help.iter().map(|c| c.name.clone())).collect(),
            [command] => help.iter().find(|c| c.name == *command).map(|c| c.choices.clone()).unwrap_or_default(),
            _ => Vec::new(),
        };
        let word = &before[start..];
        let pairs = options.into_iter().filter(|o| o.starts_with(word)).map(|o| Pair { display: o.clone(), replacement: format!("{o} ") }).collect();
        Ok((start, pairs))
    }
}

impl Hinter for Completion {
    type Hint = String;
}
impl Highlighter for Completion {}
impl Validator for Completion {}
impl Helper for Completion {}

pub fn run(runtime: &tokio::runtime::Runtime) -> anyhow::Result<()> {
    let mut shell = Shell::new(Mode::Interactive);
    let mut editor = Editor::<Completion, FileHistory>::new()?;
    let completion = Completion::default();
    let help = completion.help.clone();
    editor.set_helper(Some(completion));
    let history = config::history_path();
    if let Some(path) = &history {
        let _ = editor.load_history(path);
    }
    if let Some(host) = shell.where_to() {
        println!("r3ctl, for {host}. `help` lists the commands, Tab completes them, Ctrl-D leaves.");
    }
    loop {
        match editor.readline("r3> ") {
            Ok(line) => {
                if line.trim().is_empty() {
                    continue;
                }
                let _ = editor.add_history_entry(line.as_str());
                match runtime.block_on(shell.line(&line)) {
                    Ok(Next::Leave) => break,
                    Ok(Next::Continue) => {}
                    Err(e) => eprintln!("error: {e:#}"),
                }
                help.borrow_mut().clone_from(&shell.help);
            }
            Err(ReadlineError::Interrupted) => {}
            Err(ReadlineError::Eof) => break,
            Err(e) => return Err(e.into()),
        }
    }
    if let Some(path) = &history {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = editor.save_history(path);
    }
    Ok(())
}
