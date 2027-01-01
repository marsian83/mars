pragma Singleton
pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    readonly property string windowTitle: "Install Mars"

    readonly property string next: "Continue"

    readonly property string back: "Back"

    readonly property string skip: "Skip"

    readonly property string factHeading: "Did you know?"

    readonly property string critical: "Making room now. Keep the charger connected and don't turn the computer off."

    readonly property string fact: "A day on Mars is 24 hours and 39 minutes."

    readonly property var languages: [
        { locale: "en_US.UTF-8", name: "English (US)", hello: "Welcome to Mars", keyboard: "us", zone: "America/New_York" },
        { locale: "en_GB.UTF-8", name: "English (UK)", hello: "Welcome to Mars", keyboard: "gb", zone: "Europe/London" },
        { locale: "de_DE.UTF-8", name: "Deutsch", hello: "Willkommen bei Mars", keyboard: "de", zone: "Europe/Berlin" },
        { locale: "es_ES.UTF-8", name: "Español", hello: "Te damos la bienvenida a Mars", keyboard: "es", zone: "Europe/Madrid" },
        { locale: "fr_FR.UTF-8", name: "Français", hello: "Bienvenue sur Mars", keyboard: "fr", zone: "Europe/Paris" },
        { locale: "it_IT.UTF-8", name: "Italiano", hello: "Benvenuto su Mars", keyboard: "it", zone: "Europe/Rome" },
        { locale: "nl_NL.UTF-8", name: "Nederlands", hello: "Welkom bij Mars", keyboard: "us", zone: "Europe/Amsterdam" },
        { locale: "pl_PL.UTF-8", name: "Polski", hello: "Witaj w Mars", keyboard: "pl", zone: "Europe/Warsaw" },
        { locale: "pt_BR.UTF-8", name: "Português (Brasil)", hello: "Boas-vindas ao Mars", keyboard: "br", zone: "America/Sao_Paulo" },
        { locale: "sv_SE.UTF-8", name: "Svenska", hello: "Välkommen till Mars", keyboard: "se", zone: "Europe/Stockholm" },
        { locale: "ja_JP.UTF-8", name: "日本語", hello: "Mars へようこそ", keyboard: "jp", zone: "Asia/Tokyo" },
        { locale: "ko_KR.UTF-8", name: "한국어", hello: "Mars에 오신 것을 환영합니다", keyboard: "kr", zone: "Asia/Seoul" }
    ]

    readonly property var hello: ({
        line: "Install Mars on this computer, or try it first. Nothing changes until you pick a disk and confirm.",
        install: "Install Mars",
        tryFirst: "Try Mars first",
        language: "Language",
        waiting: "Waiting for the installer to start…"
    })

    readonly property var disk: ({
        title: "Where should Mars go?",
        oneDisk: (name, size) => `This computer has one disk: the ${name}, ${size}.`,
        manyDisks: count => `This computer has ${count} disks. Pick the one for Mars.`,
        pick: "Disk",
        noDisks: "No disk found. Mars needs one inside this computer, or plugged in.",
        scanning: "Looking at the disks…",
        whole: "Erase the whole disk",
        wholeSub: (lost, size) => lost !== "" ? `${lost} and every file on it are erased. Mars gets all ${size}.` : `Mars gets all ${size}.`,
        beside: name => `Beside ${name}`,
        besideSub: name => `${name} keeps every file. Pick ${name} or Mars each time the computer starts.`,
        free: "In the free space",
        freeSub: size => `${size} free. Nothing on the disk changes.`,
        size: "Mars gets",
        sizeOf: (mars, other, left) => `${mars} for Mars, ${left} left for ${other}`,
        check: name => `Check ${name} first`,
        checkSub: name => `Mars reads ${name}'s files to see how far it can shrink. Nothing is changed.`,
        checking: "Checking…",
        encrypt: "Encrypt Mars",
        encryptOn: "It can't be turned off later without installing again.",
        encryptOff: "Anyone holding this computer can read your files.",
        thisDisk: "This disk",
        mars: "Mars",
        other: "Other",
        unnamed: "Partition"
    })

    readonly property var confirm: ({
        erase: model => `Erase the ${model}?`,
        eraseSub: "Everything on it is erased. This can't be undone.",
        shrink: name => `Make room beside ${name}?`,
        shrinkSub: name => `${name} keeps every file. Its drive gets smaller.`,
        free: "Install in the free space?",
        freeSub: "Nothing on the disk is changed or erased.",
        lost: "Erased for good",
        changes: "What changes",
        shrinks: (name, from, to) => `${name} shrinks from ${from} to ${to}`,
        gets: size => `Mars gets ${size}`,
        encrypted: "encrypted",
        notEncrypted: "not encrypted",
        power: "Keep the charger connected. If the power fails while room is being made, it may need repair.",
        bitlocker: "I have Windows' BitLocker recovery key",
        bitlockerSub: "Windows' drive is locked with BitLocker. After this, Windows may ask for that key once.",
        typeTo: (word, verb) => `Type ${word} to ${verb}`,
        eraseVerb: model => `erase the ${model}`,
        shrinkVerb: name => `shrink ${name}`,
        freeVerb: "install in the free space",
        capitals: word => `Type it in capitals: ${word}`,
        backKeeps: "Back leaves the disk as it is.",
        noPaste: "Type the word. Pasting doesn't count.",
        eraseNext: "Erase disk and install",
        shrinkNext: name => `Shrink ${name} and install`,
        freeNext: "Install here",
        typeFirst: word => `Type ${word} first.`,
        tickFirst: "Tick that you have the BitLocker recovery key first.",
        planning: "Working out the plan…",
        mediumChecking: "Checking the USB stick…"
    })

    readonly property var keyboard: ({
        title: "Which keyboard do you have?",
        line: "Asked before any password, so everything you type next comes out as you expect.",
        search: "Search layouts",
        noun: "layouts",
        list: "Keyboard layouts",
        us: "US",
        startsAsUs: "When Mars starts, the disk passphrase is typed with a US keyboard. Everything after that uses this layout."
    })

    readonly property var account: ({
        title: "Who will use this computer?",
        line: "Your name and password sign you in and unlock the screen.",
        fullName: "Your name",
        fullNameHint: "Marsian",
        userName: "Account name",
        userNameHint: "marsian",
        home: user => `Your files go in /home/${user !== "" ? user : "…"}`,
        password: "Password",
        repeat: "Repeat it",
        mismatch: "The passwords don't match.",
        host: name => `This computer will be called ${name} on your network.`,
        fillFirst: "Fill in your name, account name and the password twice.",
        passwordAgain: "Type your password again to change the account.",
        unchanged: "Unchanged"
    })

    readonly property var passphrase: ({
        title: "Lock the disk",
        line: keyboard => `Mars asks for this at every start, before anything loads. You type it with the ${keyboard} keyboard.`,
        same: "Use my password",
        sameSub: "One thing to remember. A separate passphrase is a little safer.",
        value: "Passphrase",
        repeat: "Repeat it",
        mismatch: "The passphrases don't match.",
        strength: ["Very weak", "Weak", "Fair", "Good", "Strong"],
        weak: "Anyone holding this computer could guess a weak passphrase. Continue again to use it anyway.",
        untypable: count => count === 1 ? "One character can't be typed at the start screen. Continue again to use it anyway."
                                        : `${count} characters can't be typed at the start screen. Continue again to use it anyway.`,
        anyway: "Use it anyway",
        typeTwice: "Type the passphrase twice.",
        measuring: "Checking your password…",
        loginUntypable: "Your password has characters the start screen can't type. Turn this off and choose a passphrase.",
        unchanged: "Unchanged"
    })

    readonly property var feedback: ({
        same_as_login: "It's the same as your password.",
        straight_rows_of_keys: "Straight rows of keys are easy to guess.",
        short_keyboard_patterns: "Short keyboard patterns are easy to guess.",
        repeats_like_aaa: "Repeats like “aaa” are easy to guess.",
        repeats_like_abcabc: "Repeats like “abcabc” are easy to guess.",
        top10_password: "This is one of the most used passwords.",
        top100_password: "This is a very common password.",
        common_password: "This is a common password.",
        similar_to_common_password: "This is close to a common password.",
        sequences_like_abc: "Sequences like “abc” or “6543” are easy to guess.",
        recent_years: "Recent years are easy to guess.",
        word_by_itself: "A word by itself is easy to guess.",
        dates: "Dates are easy to guess.",
        names_by_themselves: "Names by themselves are easy to guess.",
        common_names: "Common names are easy to guess.",
        use_a_few_words: "Use a few words, and avoid common phrases.",
        no_need_for_symbols: "No need for symbols, digits or capitals.",
        add_another_word: "Add another word or two. Uncommon words are better.",
        capitals_dont_help: "Capitals don't help much.",
        all_capitals_dont_help: "All capitals are almost as easy to guess as none.",
        reversed_words_dont_help: "Words spelled backwards aren't much harder to guess.",
        predictable_substitutions: "Swaps like “@” for “a” don't help much.",
        longer_keyboard_pattern: "Use a longer keyboard pattern with more turns.",
        avoid_repeats: "Avoid repeated words and characters.",
        avoid_sequences: "Avoid sequences.",
        avoid_recent_years: "Avoid recent years.",
        avoid_years_about_you: "Avoid years that are about you.",
        avoid_dates_about_you: "Avoid dates and years that are about you."
    })

    readonly property var recovery: ({
        title: "Save your recovery key",
        line: "If the passphrase is ever forgotten, this key is the only way back into the disk. Write it down or photograph the code.",
        saved: "I saved this key somewhere other than this computer",
        tickFirst: "Tick that you saved the key.",
        waiting: "Making your key…",
        gone: "Saved. The key isn't kept on screen once it's saved.",
        code: "The recovery key as a QR code"
    })

    readonly property var wifi: ({
        title: "Connect to Wi-Fi",
        line: "Optional: Mars installs without it. Connected, the clock and time zone set themselves.",
        networks: "Networks",
        list: "Wi-Fi networks",
        none: "No networks found.",
        looking: "Looking for networks…",
        connected: "Connected",
        joining: "Joining…",
        open: "Open network",
        secured: "Needs a password",
        passwordFor: ssid => `Password for ${ssid}`,
        join: "Join",
        stop: "Stop",
        not_found: "That network is out of range now.",
        busy: "Wi-Fi is busy. Try again in a moment.",
        join_failed: "Couldn't join. Check the password.",
        open_failed: "Couldn't join. Try again, or pick another network."
    })

    readonly property var zone: ({
        title: "Where are you?",
        line: (time, day, city) => `It's ${time} on ${day} in ${city}. Search for your country if that's wrong.`,
        search: "Search a country, state, city or time zone",
        noun: "places",
        list: "Time zones",
        caption: (time, offset) => `${time} · ${offset}`
    })

    readonly property var copilot: ({
        title: "Do you have a Copilot key?",
        line: "Press it now and Mars sets it up. No key, or not sure? Skip.",
        key: "Copilot",
        keyName: got => got ? "The Copilot key, pressed" : "The Copilot key",
        waiting: "Waiting for the key…",
        where: "It's usually right of the space bar.",
        got: mode => mode === "dictation" ? "Got it. Your Copilot key starts Dictation: hold it and talk, let go and it types what you said."
                                          : "Got it. Your Copilot key works as the right Ctrl key.",
        modes: "What the key does",
        dictation: "Dictation",
        rightCtrl: "Right Ctrl",
        later: (mode, fits) => mode === "dictation" ? "The voice model downloads the first time you use it and stays on this computer."
                             : fits ? "Change it any time in Settings > Keyboard."
                             : "It usually starts Dictation, but Dictation needs 8 GB of memory. Change it any time in Settings > Keyboard."
    })

    readonly property var look: ({
        title: "Choose a look",
        line: "Everything here changes with it, the wallpaper too. Settings has more later.",
        list: "Looks"
    })

    readonly property var review: ({
        title: "Check your answers",
        line: "Choose a line to change it.",
        install: "Install",
        list: "Your answers",
        disk: "Disk",
        diskLocked: "Set when you confirmed the disk",
        keyboard: "Keyboard",
        account: "Account",
        passphrase: "Disk passphrase",
        recovery: "Recovery key",
        wifi: "Wi-Fi",
        zone: "Time zone",
        copilot: "Copilot key",
        look: "Look",
        whole: "Whole disk",
        beside: (name, size) => `Beside ${name}, ${size}`,
        free: size => `Free space, ${size}`,
        unencrypted: "not encrypted",
        account_: (full, user) => `${full} (${user})`,
        samePass: "Same as your password",
        ownPass: "Its own passphrase",
        saved: "Saved",
        offline: "Not connected",
        copilotChoices: { skipped: "Skipped", dictation: "Dictation", right_ctrl: "Right Ctrl" },
        checking: "Checking…",
        missing: "Not answered yet",
        secureBoot: "Secure Boot is on, and the installed Mars can't start while it is. When the install is done, turn it off in this computer's firmware settings as it restarts (often F2, F10, F12 or Del). Settings can turn it back on later."
    })

    readonly property var finish: ({
        waiting: "Setting up Mars…",
        ready: "Mars is ready",
        readyLine: encrypted => encrypted ? "Restart, then take out the USB stick when the screen goes dark. At start, type your disk passphrase."
                                          : "Restart, then take out the USB stick when the screen goes dark.",
        took: "Installed in",
        checked: "Checked",
        checks: encrypted => encrypted ? "Start-up entry, boot image, disk lock" : "Start-up entry, boot image",
        private_: "Nothing about you or this computer was sent anywhere. Mars has no telemetry.",
        secureBoot: "Before Mars can start, turn off Secure Boot: as the computer restarts, open its firmware settings (often F2, F10, F12 or Del) and switch Secure Boot off. Settings can turn it back on later.",
        restart: "Restart",
        failCopy: "Mars couldn't finish copying",
        failOther: "Mars couldn't finish installing",
        actions: {
            retry: "Retry",
            cancel: "Cancel the install",
            show_log: "Show the log",
            power_off: "Power off"
        },
        target: (label, device, size) => label !== "" ? `${label} (${size})` : `${device} · ${size}`,
        saveTo: "Save the log to",
        noStick: "Plug in a USB stick with room on it, then try again.",
        logSaved: name => `Saved the log to ${name}.`,
        logFailed: "Couldn't save the log there.",
        answersKept: "Your answers",
        kept: "Kept",
        hint: code => code === "clock_wrong" ? "Set today's date in the computer's firmware settings (often F2 or Del as it starts), then start from this USB stick again."
                                             : "If it stops again, try another USB port, or write the stick again.",
        stopped: "What stopped",
        exited: code => `Exited with ${code}`,
        logTitle: "The install log",
        logLine: "Scan the code with your phone to read this there and send it to us. Nothing leaves this computer unless you share it.",
        reading: "Reading the log…",
        unreadable: "Couldn't read the log.",
        code: "A code that opens this report on your phone",
        codeCaption: "Opens getmars.dev on your phone",
        saveToStick: "Save to a USB stick",
        done: "Done"
    })

    readonly property var unfinished: ({
        title: model => model !== "" ? `Mars was being installed on the ${model}` : "Mars was being installed on this computer",
        looking: "Looking at what was left…",
        working: "Working on it…",
        list: "What to do with it",
        stages: {
            nothing_changed: "It stopped before anything on the disk changed.",
            shrink_interrupted: "It stopped while making room. The other system may need a check before it starts.",
            shrunk_only: "Room was made for Mars, and nothing else was changed.",
            partial: "It stopped part-way. What was set up can't start yet.",
            complete: "Mars is on the disk, but the last steps didn't run.",
            unreadable_record: "It left a record Mars can't read, so what was done can't be told."
        },
        leavingForgets: ["shrink_interrupted", "shrunk_only"],
        leaveForgotten: { name: "Leave it as it is", line: "Nothing on the disk changes, and you're not asked about it again." },
        actions: {
            install_again: "Install again",
            remove: "Remove what was set up",
            finish: "Finish the install",
            leave: "Leave it for now",
            forget: "Forget the record"
        },
        actionLines: {
            install_again: "Start over with the same disk. Room already made is used, not made again.",
            remove: "Mars's parts are removed and the start-up menu goes back to how it was.",
            finish: "Runs the last checks and makes Mars start.",
            leave: "Nothing changes. You're asked again the next time this USB stick starts.",
            forget: "Nothing on any disk changes. Mars stops asking about it."
        },
        next: {
            install_again: "Install again",
            remove: "Remove",
            finish: "Finish",
            leave: "Continue",
            forget: "Forget"
        },
        unknownAction: "Something else",
        removeWarning: "This deletes the parts Mars made on the disk. Nothing of the other system is touched. Remove again to go ahead.",
        removeAnyway: "Remove them"
    })

    readonly property var repair: ({
        link: "Repair Mars",
        title: "Repair Mars",
        line: "Pick the Mars to repair. Nothing on the disk changes until you choose what to do.",
        list: "Mars installs",
        looking: "Looking for Mars on this computer's disks…",
        none: "No Mars was found on this computer's disks.",
        found: model => `Mars on the ${model}`,
        encrypted: "Encrypted. You unlock it next.",
        notEncrypted: "Not encrypted.",
        open: "Open",
        unlockTitle: model => `Unlock Mars on the ${model}`,
        unlockLine: "Type the disk passphrase, or the recovery key if the passphrase is lost.",
        secret: "Passphrase or recovery key",
        unlock: "Unlock",
        unlocking: "Unlocking…",
        typeFirst: "Type the passphrase or the recovery key first.",
        actionsTitle: "What should be repaired?",
        actionsLine: model => `Mars on the ${model} is open. Pick what to do.`,
        actionsList: "Repairs",
        hibernated: "Mars is hibernated on this disk. Start Mars and shut it down first. Until then, only the log can be saved.",
        leave: "Leave",
        actions: {
            fix_startup: "Fix start-up",
            undo: "Undo to an earlier point",
            reinstall: "Reinstall Mars, keep my files",
            terminal: "Open a terminal in Mars",
            save_log: "Save the log"
        },
        actionLines: {
            fix_startup: "Makes Mars's start-up entry and boot images again. Use it when Mars no longer starts.",
            undo: "Apps and system settings go back to how they were. Your files stay.",
            reinstall: "A fresh copy of the system from this USB stick. Your files and accounts stay.",
            terminal: "A command line inside Mars, as root, to fix something by hand.",
            save_log: "Copies what happened to a USB stick, to share when asking for help."
        },
        next: {
            fix_startup: "Fix start-up",
            undo: "Continue",
            reinstall: "Continue",
            terminal: "Open terminal",
            save_log: "Save the log"
        },
        undoTitle: "Undo to an earlier point",
        undoLine: "Apps and system settings return to how they were at the point you pick. Your files in your home folder stay as they are.",
        points: "Undo points",
        noPoints: "There are no undo points on this Mars yet.",
        restartNow: "Restart when it's set up",
        restartNowSub: "Off: it happens the next time this computer starts.",
        undoAndRestart: "Undo and restart",
        undo: "Undo",
        reinstallTitle: "Reinstall Mars and keep your files?",
        reinstallLine: "The system is replaced with a fresh copy from this USB stick. Nothing is erased.",
        stays: "Stays",
        staysWhat: "Your files, and your accounts with their passwords",
        replaced: "Replaced",
        replacedWhat: "The system, and apps you added to it",
        keptAside: "Kept aside",
        keptAsideWhat: "The old system, as it was",
        reinstall: "Reinstall",
        taskWait: "Keep the computer on until this is done.",
        working: "Working on it…",
        restarting: "Restarting…",
        restart: "Restart",
        terminalOpen: screen => `A terminal is open on screen ${screen}. Type exit there to come back.`,
        closeTerminal: "Close the terminal"
    })

    readonly property var away: ({
        titles: {
            refused: "This installer can't start",
            lost: "The installer stopped answering",
            elsewhere: "Installing in another window"
        },
        lines: {
            lost: "Waiting for it to come back. Your answers are kept.",
            elsewhere: "Mars is being installed from another window on this computer. Take over to go on here."
        },
        takeOver: "Take over",
        waiting: "Waiting for the installer…",
        quit: "Use the text installer",
        powerOffRefused: "This computer didn't power off. Hold its power button to turn it off."
    })

    readonly property var busy: ({
        save_log: "Saving the log…",
        try_mars: "Starting Mars to try…"
    })

    readonly property var cancel: ({
        button: "Cancel the install",
        verb: "Cancel the install",
        heading: "Stop installing and undo what was done to the disk?"
    })

    readonly property var pick: ({
        suggested: "Suggested",
        searchAll: (count, noun) => `Search shows all ${count} ${noun}`,
        matches: count => count === 1 ? "1 match" : `${count} matches`,
        of: (count, noun) => `of ${count} ${noun}`,
        none: query => `Nothing matches “${query}”`
    })

    function feedbackLine(codes: var): string {
        return (codes ?? []).map(code => feedback[code] ?? "").filter(line => line !== "").slice(0, 1).join("")
    }
}
