pub(crate) mod common {
    pub(crate) const WINDOW_TITLE: &str = "Install Mars";
    pub(crate) const NEXT: &str = "Continue";
    pub(crate) const BACK: &str = "Back";
    pub(crate) const SKIP: &str = "Skip";
    pub(crate) const CRITICAL: &str =
        "Making room now. Keep the charger connected and don't turn the computer off.";
}

pub(crate) mod keys {
    pub(crate) const ENTER: &str = "Enter";
    pub(crate) const ESCAPE: &str = "Esc";
    pub(crate) const SPACE: &str = "Space";
    pub(crate) const TAB: &str = "Tab";
    pub(crate) const ARROWS: &str = "Arrows";
    pub(crate) const SAVE_LOG: &str = "S";
    pub(crate) const PICK: &str = "Pick";
    pub(crate) const TICK: &str = "Tick";
    pub(crate) const SWITCH: &str = "Switch";
    pub(crate) const CHANGE: &str = "Change";
    pub(crate) const NEXT_FIELD: &str = "Next field";
    pub(crate) const REPAIR: &str = "R";
    pub(crate) const LEAVE: &str = "L";
    pub(crate) const CANCEL: &str = "Ctrl+X";
    pub(crate) const TRY: &str = "T";
}

pub(crate) mod control {
    pub(crate) const TITLE: &str = "Another installer window is open. Take over?";
    pub(crate) const LINE: &str =
        "It may have stopped answering. Taking over moves the install here; nothing is lost.";
    pub(crate) const TAKE_OVER: &str = "Take over";
    pub(crate) const PROGRESS: &str = "Where the install is";
}

pub(crate) mod progress {
    use mars_install_proto::Step;

    #[must_use]
    pub(crate) fn step_name(step: Step) -> &'static str {
        match step {
            Step::Preflight => "Checking the disk",
            Step::Shrink => "Making room",
            Step::Partition => "Setting up the disk",
            Step::Format => "Preparing the disk",
            Step::WriteImage => "Copying Mars",
            Step::Keys => "Setting up the disk lock",
            Step::ApplyAnswers => "Applying your answers",
            Step::MachinePackages => "Adding this computer's drivers",
            Step::BootSetup => "Setting up start-up",
            Step::Checks => "Checking the install",
            Step::FirmwareEntry => "Adding the start-up entry",
            Step::Finalize => "Finishing up",
        }
    }

    pub(crate) const PENDING: &str = "Waiting";
    pub(crate) const DONE: &str = "Done";
    pub(crate) const FAILED: &str = "Stopped";
    pub(crate) const SKIPPED: &str = "Not needed";
    pub(crate) const RUNNING: &str = "Working";

    #[must_use]
    pub(crate) fn percent(done: u64, total: u64) -> String {
        let percent = done.saturating_mul(100).checked_div(total).unwrap_or(0);
        format!("{percent} %")
    }
}

pub(crate) mod hello {
    pub(crate) const LINE: &str = "Install Mars on this computer, or try it first. Nothing changes until you pick a disk and confirm.";
    pub(crate) const INSTALL: &str = "Install Mars";
    pub(crate) const TRY: &str = "Try Mars";
    pub(crate) const LANGUAGE: &str = "Language";
    pub(crate) const WAITING: &str = "Waiting for the installer to start…";
}

pub(crate) mod disk {
    pub(crate) const TITLE: &str = "Where should Mars go?";
    pub(crate) const PICK: &str = "Disk";
    pub(crate) const NO_DISKS: &str =
        "No disk found. Mars needs one inside this computer, or plugged in.";
    pub(crate) const SCANNING: &str = "Looking at the disks…";
    pub(crate) const WHOLE: &str = "Erase the whole disk";
    pub(crate) const FREE: &str = "In the free space";
    pub(crate) const SIZE: &str = "Mars gets";
    pub(crate) const CHECKING: &str = "Checking…";
    pub(crate) const ENCRYPT: &str = "Encrypt Mars";
    pub(crate) const ENCRYPT_ON: &str = "You choose the passphrase in a minute. It can't be turned off later without installing again.";
    pub(crate) const ENCRYPT_OFF: &str = "Anyone holding this computer can read your files. It can't be turned on later without installing again.";
    pub(crate) const UNNAMED: &str = "Partition";

    #[must_use]
    pub(crate) fn one_disk(name: &str, size: &str) -> String {
        format!("This computer has one disk: the {name}, {size}.")
    }

    #[must_use]
    pub(crate) fn many_disks(count: usize) -> String {
        format!("This computer has {count} disks. Pick the one for Mars.")
    }

    #[must_use]
    pub(crate) fn whole_sub(lost: &str, size: &str) -> String {
        if lost.is_empty() {
            format!("Mars gets all {size}.")
        } else {
            format!("{lost} and every file on it are erased. Mars gets all {size}.")
        }
    }

    #[must_use]
    pub(crate) fn beside(name: &str) -> String {
        format!("Beside {name}")
    }

    #[must_use]
    pub(crate) fn beside_sub(name: &str) -> String {
        format!("{name} keeps every file. Pick {name} or Mars each time the computer starts.")
    }

    #[must_use]
    pub(crate) fn free_sub(size: &str) -> String {
        format!("{size} free. Nothing on the disk changes.")
    }

    #[must_use]
    pub(crate) fn size_of(mars: &str, other: &str, left: &str) -> String {
        format!("{mars} for Mars, {left} left for {other}")
    }

    #[must_use]
    pub(crate) fn check(name: &str) -> String {
        format!("Check {name} first")
    }

    #[must_use]
    pub(crate) fn check_sub(name: &str) -> String {
        format!("Mars reads {name}'s files to see how far it can shrink. Nothing is changed.")
    }
}

pub(crate) mod confirm {
    pub(crate) const ERASE_SUB: &str = "Everything on it is erased. This can't be undone.";
    pub(crate) const FREE: &str = "Install in the free space?";
    pub(crate) const FREE_SUB: &str = "Nothing on the disk is changed or erased.";
    pub(crate) const LOST: &str = "Erased for good";
    pub(crate) const ENCRYPTED: &str = "encrypted";
    pub(crate) const NOT_ENCRYPTED: &str = "not encrypted";
    pub(crate) const POWER: &str = "Keep the charger connected. If the power fails while room is being made, it may need repair.";
    pub(crate) const MEDIUM_CHECKING: &str = "Checking the USB stick…";
    pub(crate) const MEDIUM_FAILED: &str =
        "This USB stick is damaged. Write it again, or use another stick.";
    pub(crate) const BITLOCKER: &str = "I have Windows' BitLocker recovery key";
    pub(crate) const BITLOCKER_SUB: &str =
        "Windows' drive is locked with BitLocker. After this, Windows may ask for that key once.";
    pub(crate) const FREE_VERB: &str = "install in the free space";
    pub(crate) const BACK_KEEPS: &str = "Back leaves the disk as it is.";
    pub(crate) const NO_PASTE: &str = "Type the word. Pasting doesn't count.";
    pub(crate) const ERASE_NEXT: &str = "Erase disk and install";
    pub(crate) const FREE_NEXT: &str = "Install here";
    pub(crate) const TICK_FIRST: &str = "Tick that you have the BitLocker recovery key first.";
    pub(crate) const PLANNING: &str = "Working out the plan…";

    #[must_use]
    pub(crate) fn erase(model: &str) -> String {
        format!("Erase the {model}?")
    }

    #[must_use]
    pub(crate) fn shrink(name: &str) -> String {
        format!("Make room beside {name}?")
    }

    #[must_use]
    pub(crate) fn shrink_sub(name: &str) -> String {
        format!("{name} keeps every file. Its drive gets smaller.")
    }

    #[must_use]
    pub(crate) fn shrinks(name: &str, from: &str, to: &str) -> String {
        format!("{name} shrinks from {from} to {to}")
    }

    #[must_use]
    pub(crate) fn gets(size: &str) -> String {
        format!("Mars gets {size}")
    }

    #[must_use]
    pub(crate) fn type_to(word: &str, verb: &str) -> String {
        format!("Type {word} to {verb}")
    }

    #[must_use]
    pub(crate) fn erase_verb(model: &str) -> String {
        format!("erase the {model}")
    }

    #[must_use]
    pub(crate) fn shrink_verb(name: &str) -> String {
        format!("shrink {name}")
    }

    #[must_use]
    pub(crate) fn capitals(word: &str) -> String {
        format!("Type it in capitals: {word}")
    }

    #[must_use]
    pub(crate) fn shrink_next(name: &str) -> String {
        format!("Shrink {name} and install")
    }

    #[must_use]
    pub(crate) fn type_first(word: &str) -> String {
        format!("Type {word} first.")
    }

    #[must_use]
    pub(crate) fn more_parts(count: usize) -> String {
        if count == 1 {
            "1 more part".to_owned()
        } else {
            format!("{count} more parts")
        }
    }
}

pub(crate) mod keyboard {
    pub(crate) const TITLE: &str = "Which keyboard do you have?";
    pub(crate) const LINE: &str =
        "Asked before any password, so everything you type next comes out as you expect.";
    pub(crate) const SEARCH: &str = "Search layouts";
    pub(crate) const NOUN: &str = "layouts";
    pub(crate) const US: &str = "US";
    pub(crate) const STARTS_AS_US: &str = "When Mars starts, the disk passphrase is typed with a US keyboard. Everything after that uses this layout.";
}

pub(crate) mod account {
    pub(crate) const TITLE: &str = "Who will use this computer?";
    pub(crate) const LINE: &str = "Your name and password sign you in and unlock the screen.";
    pub(crate) const FULL_NAME: &str = "Your name";
    pub(crate) const FULL_NAME_HINT: &str = "Alice Martin";
    pub(crate) const USER_NAME: &str = "Account name";
    pub(crate) const USER_NAME_HINT: &str = "alice";
    pub(crate) const PASSWORD: &str = "Password";
    pub(crate) const REPEAT: &str = "Repeat it";
    pub(crate) const MISMATCH: &str = "The passwords don't match.";
    pub(crate) const FILL_FIRST: &str = "Fill in your name, account name and the password twice.";

    #[must_use]
    pub(crate) fn home(user: &str) -> String {
        let user = if user.is_empty() { "…" } else { user };
        format!("Your files go in /home/{user}")
    }

    #[must_use]
    pub(crate) fn host(name: &str) -> String {
        format!("This computer will be called {name} on your network.")
    }
}

pub(crate) mod passphrase {
    pub(crate) const TITLE: &str = "Lock the disk";
    pub(crate) const SAME: &str = "Use my password";
    pub(crate) const SAME_SUB: &str =
        "One thing to remember. A separate passphrase is a little safer.";
    pub(crate) const VALUE: &str = "Passphrase";
    pub(crate) const REPEAT: &str = "Repeat it";
    pub(crate) const MISMATCH: &str = "The passphrases don't match.";
    pub(crate) const STRENGTH: [&str; 5] = ["Very weak", "Weak", "Fair", "Good", "Strong"];
    pub(crate) const WEAK: &str = "Anyone holding this computer could guess a weak passphrase. Continue again to use it anyway.";
    pub(crate) const ANYWAY: &str = "Use it anyway";
    pub(crate) const TYPE_TWICE: &str = "Type the passphrase twice.";
    pub(crate) const TYPE_LOGIN: &str = "Type a password on the account step first.";
    pub(crate) const LOGIN_UNTYPABLE: &str = "Your password has characters the start screen can't type. Turn this off and choose a passphrase.";

    #[must_use]
    pub(crate) fn line(keyboard: &str) -> String {
        format!(
            "Mars asks for this at every start, before anything loads. You type it with the {keyboard} keyboard."
        )
    }

    #[must_use]
    pub(crate) fn untypable(count: usize) -> String {
        if count == 1 {
            "One character can't be typed at the start screen. Continue again to use it anyway."
                .to_owned()
        } else {
            format!(
                "{count} characters can't be typed at the start screen. Continue again to use it anyway."
            )
        }
    }
}

pub(crate) mod recovery {
    pub(crate) const TITLE: &str = "Save your recovery key";
    pub(crate) const LINE: &str = "If the passphrase is ever forgotten, this key is the only way back into the disk. Write it down or photograph the code.";
    pub(crate) const SAVED: &str = "I saved this key somewhere other than this computer";
    pub(crate) const TICK_FIRST: &str = "Tick that you saved the key.";
    pub(crate) const WAITING: &str = "Making your key…";
}

pub(crate) mod wifi {
    pub(crate) const TITLE: &str = "Connect to Wi-Fi";
    pub(crate) const LINE: &str =
        "Optional: Mars installs without it. Connected, the clock and time zone set themselves.";
    pub(crate) const NETWORKS: &str = "Networks";
    pub(crate) const NONE: &str = "No networks found.";
    pub(crate) const LOOKING: &str = "Looking for networks…";
    pub(crate) const NO_WIFI: &str = "No Wi-Fi found.";
    pub(crate) const CONNECTED: &str = "Connected";
    pub(crate) const JOINING: &str = "Joining…";
    pub(crate) const OPEN: &str = "Open network";
    pub(crate) const SECURED: &str = "Needs a password";
    pub(crate) const JOIN: &str = "Join";
    pub(crate) const STOP: &str = "Stop";
    pub(crate) const NOT_FOUND: &str = "That network is out of range now.";
    pub(crate) const JOIN_FAILED: &str = "Couldn't join. Check the password.";
    pub(crate) const REFUSED: &str = "Couldn't join that network.";
    pub(crate) const TIMED_OUT: &str = "That network didn't answer in time. Try again.";

    #[must_use]
    pub(crate) fn password_for(ssid: &str) -> String {
        format!("Password for {ssid}")
    }
}

pub(crate) mod zone {
    pub(crate) const TITLE: &str = "Where are you?";
    pub(crate) const SEARCH: &str = "Search a city, country or UTC offset";
    pub(crate) const NOUN: &str = "places";

    #[must_use]
    pub(crate) fn line(time: &str, day: &str, city: &str) -> String {
        format!("It's {time} on {day} in {city}. Search for your city if that's wrong.")
    }

    #[must_use]
    pub(crate) fn caption(time: &str, offset: &str) -> String {
        format!("{time} · {offset}")
    }
}

pub(crate) mod look {
    pub(crate) const TITLE: &str = "Choose a look";
    pub(crate) const LINE: &str =
        "Everything here changes with it, the wallpaper too. Settings has more later.";
}

pub(crate) mod review {
    pub(crate) const TITLE: &str = "Check your answers";
    pub(crate) const LINE: &str = "Choose a line to change it.";
    pub(crate) const INSTALL: &str = "Install";
    pub(crate) const DISK: &str = "Disk";
    pub(crate) const DISK_LOCKED: &str = "Set when you confirmed the disk";
    pub(crate) const KEYBOARD: &str = "Keyboard";
    pub(crate) const ACCOUNT: &str = "Account";
    pub(crate) const PASSPHRASE: &str = "Disk passphrase";
    pub(crate) const WIFI: &str = "Wi-Fi";
    pub(crate) const ZONE: &str = "Time zone";
    pub(crate) const LOOK: &str = "Look";
    pub(crate) const WHOLE: &str = "Whole disk";
    pub(crate) const UNENCRYPTED: &str = "not encrypted";
    pub(crate) const SAME_PASS: &str = "Same as your password";
    pub(crate) const OWN_PASS: &str = "Its own passphrase";
    pub(crate) const OFFLINE: &str = "Not connected";
    pub(crate) const CHECKING: &str = "Checking…";
    pub(crate) const MISSING: &str = "Not answered yet";
    pub(crate) const SECURE_BOOT: &str = "Secure Boot is on, and the installed Mars can't start while it is. When the install is done, turn it off in this computer's firmware settings as it restarts (often F2, F10, F12 or Del). Settings can turn it back on later.";

    #[must_use]
    pub(crate) fn beside(name: &str, size: &str) -> String {
        format!("Beside {name}, {size}")
    }

    #[must_use]
    pub(crate) fn free(size: &str) -> String {
        format!("Free space, {size}")
    }

    #[must_use]
    pub(crate) fn account(full: &str, user: &str) -> String {
        format!("{full} ({user})")
    }
}

pub(crate) mod finish {
    pub(crate) const WAITING: &str = "Setting up Mars…";
    pub(crate) const READY: &str = "Mars is ready";
    pub(crate) const TOOK: &str = "Installed in";
    pub(crate) const CHECKED: &str = "Checked";
    pub(crate) const CHECKS: &str = "Start-up entry, boot image, disk lock";
    pub(crate) const PRIVATE: &str =
        "Nothing about you or this computer was sent anywhere. Mars has no telemetry.";
    pub(crate) const SECURE_BOOT: &str = "Before Mars can start, turn off Secure Boot: as the computer restarts, open its firmware settings (often F2, F10, F12 or Del) and switch Secure Boot off. Settings can turn it back on later.";
    pub(crate) const RESTART: &str = "Restart";
    pub(crate) const FAIL_COPY: &str = "Mars couldn't finish copying";
    pub(crate) const FAIL_OTHER: &str = "Mars couldn't finish installing";
    pub(crate) const RETRY: &str = "Retry";
    pub(crate) const CANCEL: &str = "Cancel the install";
    pub(crate) const CANCEL_ASK: &str = "Stop installing and undo what was done to the disk?";
    pub(crate) const POWER_OFF: &str = "Power off";
    pub(crate) const SAVE_LOG: &str = "Save the log";
    pub(crate) const SAVE_TO: &str = "Save the log to";
    pub(crate) const NO_STICK: &str = "Plug in a USB stick with room on it, then try again.";
    pub(crate) const LOG_FAILED: &str = "Couldn't save the log there.";
    pub(crate) const ANSWERS_KEPT: &str = "Your answers";
    pub(crate) const KEPT: &str = "Kept";
    pub(crate) const HINT: &str =
        "If it stops again, try another USB port, or write the stick again.";

    #[must_use]
    pub(crate) fn ready_line(encrypted: bool) -> &'static str {
        if encrypted {
            "Restart, then take out the USB stick when the screen goes dark. At start, type your disk passphrase."
        } else {
            "Restart, then take out the USB stick when the screen goes dark."
        }
    }

    #[must_use]
    pub(crate) fn log_saved(name: &str) -> String {
        format!("Saved the log to {name}.")
    }
}

pub(crate) mod unfinished {
    pub(crate) const LOOKING: &str = "Looking at what was left…";
    pub(crate) const WORKING: &str = "Working on it…";
    pub(crate) const REMOVE_WARNING: &str = "This deletes the parts Mars made on the disk. Nothing of the other system is touched. Remove again to go ahead.";
    pub(crate) const REMOVE_ANYWAY: &str = "Remove them";

    #[must_use]
    pub(crate) fn title(model: &str) -> String {
        if model.is_empty() {
            "Mars was being installed on this computer".to_owned()
        } else {
            format!("Mars was being installed on the {model}")
        }
    }
}

pub(crate) mod pick {
    pub(crate) const SUGGESTED: &str = "Suggested";

    #[must_use]
    pub(crate) fn search_all(count: usize, noun: &str) -> String {
        format!("Search shows all {count} {noun}")
    }

    #[must_use]
    pub(crate) fn matches(count: usize) -> String {
        if count == 1 {
            "1 match".to_owned()
        } else {
            format!("{count} matches")
        }
    }

    #[must_use]
    pub(crate) fn of(count: usize, noun: &str) -> String {
        format!("of {count} {noun}")
    }

    #[must_use]
    pub(crate) fn none(query: &str) -> String {
        format!("Nothing matches “{query}”")
    }
}

pub(crate) mod repair {
    pub(crate) const LINK: &str = "Repair Mars";
    pub(crate) const TITLE: &str = "Repair Mars";
    pub(crate) const LINE: &str =
        "Pick the Mars to repair. Nothing on the disk changes until you choose what to do.";
    pub(crate) const LOOKING: &str = "Looking for Mars on this computer's disks…";
    pub(crate) const NONE: &str = "No Mars was found on this computer's disks.";
    pub(crate) const ENCRYPTED: &str = "Encrypted. You unlock it next.";
    pub(crate) const NOT_ENCRYPTED: &str = "Not encrypted.";
    pub(crate) const OPEN: &str = "Open";
    pub(crate) const UNLOCK_LINE: &str =
        "Type the disk passphrase, or the recovery key if the passphrase is lost.";
    pub(crate) const SECRET: &str = "Passphrase or recovery key";
    pub(crate) const UNLOCK: &str = "Unlock";
    pub(crate) const UNLOCKING: &str = "Unlocking…";
    pub(crate) const TYPE_FIRST: &str = "Type the passphrase or the recovery key first.";
    pub(crate) const ACTIONS_TITLE: &str = "What should be repaired?";
    pub(crate) const HIBERNATED: &str = "Mars is hibernated on this disk. Start Mars and shut it down first. Until then, only the log can be saved.";
    pub(crate) const LEAVE: &str = "Leave";
    pub(crate) const FIX: &str = "Fix start-up";
    pub(crate) const FIX_SUB: &str =
        "Makes Mars's start-up entry and boot images again. Use it when Mars no longer starts.";
    pub(crate) const UNDO: &str = "Undo to an earlier point";
    pub(crate) const UNDO_SUB: &str =
        "Apps and system settings go back to how they were. Your files stay.";
    pub(crate) const REINSTALL: &str = "Reinstall Mars, keep my files";
    pub(crate) const REINSTALL_SUB: &str =
        "A fresh copy of the system from this USB stick. Your files and accounts stay.";
    pub(crate) const TERMINAL: &str = "Open a terminal in Mars";
    pub(crate) const TERMINAL_SUB: &str =
        "A command line inside Mars, as root, to fix something by hand.";
    pub(crate) const SAVE_LOG: &str = "Save the log";
    pub(crate) const SAVE_LOG_SUB: &str =
        "Copies what happened to a USB stick, to share when asking for help.";
    pub(crate) const OPEN_TERMINAL: &str = "Open terminal";
    pub(crate) const CLOSE_TERMINAL: &str = "Close the terminal";
    pub(crate) const UNDO_TITLE: &str = "Undo to an earlier point";
    pub(crate) const UNDO_LINE: &str = "Apps and system settings return to how they were at the point you pick. Your files in your home folder stay as they are.";
    pub(crate) const NO_POINTS: &str = "There are no undo points on this Mars yet.";
    pub(crate) const RESTART_NOW: &str = "Restart when it's set up";
    pub(crate) const RESTART_NOW_SUB: &str = "Off: it happens the next time this computer starts.";
    pub(crate) const UNDO_AND_RESTART: &str = "Undo and restart";
    pub(crate) const UNDO_NEXT: &str = "Undo";
    pub(crate) const REINSTALL_TITLE: &str = "Reinstall Mars and keep your files?";
    pub(crate) const REINSTALL_LINE: &str =
        "The system is replaced with a fresh copy from this USB stick. Nothing is erased.";
    pub(crate) const STAYS: &str = "Stays";
    pub(crate) const STAYS_WHAT: &str = "Your files, and your accounts with their passwords";
    pub(crate) const REPLACED: &str = "Replaced";
    pub(crate) const REPLACED_WHAT: &str = "The system, and apps you added to it";
    pub(crate) const KEPT_ASIDE: &str = "Kept aside";
    pub(crate) const KEPT_ASIDE_WHAT: &str = "The old system, as it was";
    pub(crate) const REINSTALL_NEXT: &str = "Reinstall";
    pub(crate) const TASK_WAIT: &str = "Keep the computer on until this is done.";
    pub(crate) const RESTARTING: &str = "Restarting…";
    pub(crate) const RESTART: &str = "Restart";

    #[must_use]
    pub(crate) fn terminal_open(screen: u8) -> String {
        format!("A terminal is open on screen {screen}. Type exit there to come back.")
    }

    #[must_use]
    pub(crate) fn found(model: &str) -> String {
        format!("Mars on the {model}")
    }

    #[must_use]
    pub(crate) fn unlock_title(model: &str) -> String {
        format!("Unlock Mars on the {model}")
    }

    #[must_use]
    pub(crate) fn actions_line(model: &str) -> String {
        format!("Mars on the {model} is open. Pick what to do.")
    }
}
