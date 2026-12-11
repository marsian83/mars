use std::io::{self, BufRead, Write};
use std::process;

use rustix::process::getuid;

use crate::asking::{Answer, Asker, Kind, Unanswered};
use crate::options::{self, OptionSet};
use crate::settings::Settings;
use crate::wire::{self, CommandLine, Refusal};

#[cfg(test)]
mod tests;

const ONE_BUTTON: &str = "--one-button";
const FLAVOR: &str = "mars";
const ACTED_ON: [&str; 16] = [
    "OPTION",
    "BYE",
    "RESET",
    "HELP",
    "GETINFO",
    "GETPIN",
    "CONFIRM",
    "MESSAGE",
    "SETDESC",
    "SETPROMPT",
    "SETERROR",
    "SETOK",
    "SETCANCEL",
    "SETNOTOK",
    "SETREPEAT",
    "SETTIMEOUT",
];
const ACCEPTED: [&str; 10] = [
    "NOP",
    "SETTITLE",
    "SETREPEATERROR",
    "SETREPEATOK",
    "SETKEYINFO",
    "SETQUALITYBAR",
    "SETQUALITYBAR_TT",
    "SETGENPIN",
    "SETGENPIN_TT",
    "CLEARPASSPHRASE",
];

pub(crate) struct Session<R, W, A> {
    input: R,
    output: W,
    asker: A,
    settings: Settings,
}

enum Turn {
    Reply(Vec<u8>),
    LastReply(Vec<u8>),
    HangUp,
}

impl<R: BufRead, W: Write, A: Asker> Session<R, W, A> {
    pub(crate) fn new(input: R, output: W, asker: A) -> Session<R, W, A> {
        Session {
            input,
            output,
            asker,
            settings: Settings::default(),
        }
    }

    pub(crate) fn run(mut self) -> io::Result<()> {
        let greeting = format!("Pleased to meet you, process {}", process::id());
        self.send(&wire::ok_saying(&greeting))?;
        let mut line = Vec::new();
        while wire::read_line(&mut self.input, &mut line)? {
            if line.is_empty() || line.starts_with(b"#") {
                continue;
            }
            match self.turn(&wire::command_line(&line)) {
                Turn::Reply(reply) => self.send(&reply)?,
                Turn::LastReply(reply) => return self.send(&reply),
                Turn::HangUp => return Ok(()),
            }
        }
        Ok(())
    }

    fn send(&mut self, reply: &[u8]) -> io::Result<()> {
        self.output.write_all(reply)?;
        self.output.flush()
    }

    fn turn(&mut self, command: &CommandLine<'_>) -> Turn {
        let argument = String::from_utf8_lossy(command.argument);
        let reply = match command.name.as_str() {
            "GETPIN" => return self.get_passphrase(),
            "CONFIRM" if argument.contains(ONE_BUTTON) => return self.show_message(),
            "CONFIRM" => return self.confirm(),
            "MESSAGE" => return self.show_message(),
            "BYE" => return Turn::LastReply(wire::ok_saying("closing connection")),
            "RESET" => {
                self.settings.reset();
                wire::ok()
            }
            "OPTION" => self.set_option(&argument),
            "GETINFO" => info(argument.trim()),
            "HELP" => help(),
            name if self.settings.apply(name, command.argument) || ACCEPTED.contains(&name) => {
                wire::ok()
            }
            _ => wire::refused(Refusal::UnknownCommand),
        };
        Turn::Reply(reply)
    }

    fn set_option(&mut self, argument: &str) -> Vec<u8> {
        match options::parse(argument, getuid().as_raw()) {
            Ok(OptionSet::Owner(pid)) => self.settings.set_owner(pid),
            Ok(OptionSet::Unused) => {}
            Err(options::NoOptionName) => return wire::refused(Refusal::BadSyntax),
        }
        wire::ok()
    }

    fn ask(&mut self, kind: Kind) -> Result<Answer, Unanswered> {
        let answer = self.asker.ask(&self.settings.question(kind));
        self.settings.asked(kind);
        answer
    }

    fn get_passphrase(&mut self) -> Turn {
        let repeated = self.settings.repeats();
        match self.ask(Kind::Passphrase) {
            Ok(Answer(passphrase)) => Turn::Reply(wire::passphrase(&passphrase, repeated)),
            Err(why) => unanswered(why),
        }
    }

    fn confirm(&mut self) -> Turn {
        match self.ask(Kind::Confirm) {
            Ok(_) => Turn::Reply(wire::ok()),
            Err(why) => unanswered(why),
        }
    }

    fn show_message(&mut self) -> Turn {
        match self.ask(Kind::Message) {
            Ok(_) | Err(Unanswered::Dismissed) => Turn::Reply(wire::ok()),
            Err(why) => unanswered(why),
        }
    }
}

fn unanswered(why: Unanswered) -> Turn {
    let refusal = match why {
        Unanswered::CallerGone => return Turn::HangUp,
        Unanswered::Refused => Refusal::NotConfirmed,
        Unanswered::TimedOut => Refusal::TimedOut,
        Unanswered::Dismissed | Unanswered::Unavailable => Refusal::Canceled,
    };
    Turn::Reply(wire::refused(refusal))
}

fn info(what: &str) -> Vec<u8> {
    match what {
        "version" => wire::data(env!("CARGO_PKG_VERSION")),
        "flavor" => wire::data(FLAVOR),
        "pid" => wire::data(&process::id().to_string()),
        _ => wire::refused(Refusal::BadParameter),
    }
}

fn help() -> Vec<u8> {
    let mut reply = Vec::new();
    for command in ACTED_ON.iter().chain(&ACCEPTED) {
        reply.extend_from_slice(format!("# {command}\n").as_bytes());
    }
    reply.extend_from_slice(&wire::ok());
    reply
}
