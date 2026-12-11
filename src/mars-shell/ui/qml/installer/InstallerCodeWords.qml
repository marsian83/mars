pragma Singleton
pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    readonly property var steps: ({
        preflight: "while checking the disk",
        shrink: "while making room",
        partition: "while setting up the disk",
        format: "while preparing the disk",
        write_image: "while copying Mars",
        keys: "while setting up the disk lock",
        apply_answers: "while applying your answers",
        machine_packages: "while adding this computer's drivers",
        boot_setup: "while setting up start-up",
        checks: "while checking the install",
        firmware_entry: "while adding the start-up entry",
        finalize: "while finishing up"
    })

    readonly property var checks: ({
        image: "the copied system",
        luks_header: "the disk lock",
        luks_slots: "the disk lock's keys",
        table: "the partition table",
        subvolumes: "the system's folders",
        fstab: "the list of disks to mount",
        boot_image_config: "the boot image settings",
        splash: "the start-up screen",
        boot_image: "the boot image",
        boot_image_cmdline: "the boot image's settings",
        boot_image_kernel: "the boot image's kernel",
        boot_image_os: "the boot image's system name",
        startup_keymap: "the start-up keyboard",
        loader: "the start-up menu",
        windows_esp: "Windows' start-up files",
        signatures: "the Secure Boot signatures",
        swap_file: "the swap file",
        packages: "the installed apps",
        update_done: "the first update"
    })

    readonly property var changes: ({
        partition_table_written: change => `The partition table on ${change.disk} was written.`,
        partition_created: () => "A partition for Mars was made.",
        partition_shrunk: change => `A partition shrank from ${Format.bytes(change.from_bytes)} to ${Format.bytes(change.to_bytes)}.`,
        filesystem_shrunk: change => `A partition's file system shrank from ${Format.bytes(change.from_bytes)} to ${Format.bytes(change.to_bytes)}, but the partition itself didn't.`,
        file_added_to_esp: change => `A start-up file was added: ${change.path}`,
        firmware_entry_added: () => "A start-up entry was added.",
        startup_files_written: () => "Mars's start-up files were written again.",
        system_set_aside: () => "The old system was kept aside, as it was.",
        neighbour_unverified: () => "The shrunk partition couldn't be read back. Check it before you use it.",
        filesystem_repaired: () => "The partition's file system needed a repair, so nothing was shrunk.",
        startup_order_may_have_changed: () => "The computer's start-up order may have changed."
    })

    readonly property var needs: ({
        keyboard: "keyboard",
        language: "language",
        timezone: "time zone",
        hostname: "computer name",
        user: "account",
        disk_passphrase: "disk passphrase",
        theme: "look",
        wifi: "Wi-Fi",
        secure_boot_after_first_start: "Secure Boot",
        copilot_key: "Copilot key",
        recovery_key_saved: "saving the recovery key",
        finish: "Install"
    })

    readonly property var errors: ({
        disk_changed: "The disk changed while Mars was being installed.",
        tool_failed: "A step stopped with an error.",
        verify_failed: "What was copied doesn't match the USB stick.",
        not_enough_space: "The disk ran out of room.",
        image_damaged: "Part of the USB stick can't be read. Write the stick again.",
        firmware_refused: "The computer's firmware refused the new start-up entry.",
        firmware_restore_failed: "The start-up order couldn't be put back. The computer may start another system first.",
        power_lost: "The power was cut.",
        cancelled: "The install was stopped.",
        answer_refused: "One of your answers couldn't be used. Go back and check it."
    })

    readonly property var effects: ({
        untouched: "Nothing on the disk was changed.",
        rolled_back: "The disk is back as it was.",
        changed_safely: "A few parts of the disk were changed, and nothing on it was lost.",
        unfinished: "The disk is part-way set up. Start from this USB stick again to finish or undo it."
    })

    readonly property var refusals: ({
        not_uefi: () => "The USB stick started in legacy mode. Restart, and pick its UEFI entry in the boot menu.",
        read_only: () => "This disk is read-only.",
        too_small: why => `Mars needs ${Format.bytes(why.need_bytes)}. This disk has ${Format.bytes(why.have_bytes)}.`,
        mounted: why => `${why.device} is in use at ${why.at}.`,
        swap_on: why => `${why.device} is in use as swap.`,
        held: why => `${why.device} is in use by ${why.holder}.`,
        busy: why => `${why.device} is busy.`,
        firmware_raid: () => "This disk is part of a RAID set made by the computer's firmware.",
        shared_id: () => "Two disks here share one ID, so Mars can't tell them apart.",
        cant_tell: () => "Mars can't read this disk well enough to be sure what's on it.",
        unaligned_start: () => "This partition doesn't start where Mars can safely shrink it.",
        hibernated: () => "Windows is hibernated, not shut down. Start Windows and shut it down while holding Shift.",
        bitlocker: () => "Windows' drive is locked with BitLocker, so it can't be shrunk. Turn BitLocker off in Windows first.",
        ntfs_dirty: () => "Windows didn't shut down cleanly. Start Windows and shut it down.",
        mbr_table: () => "This disk uses the old MBR layout. Mars can go beside another system only on a GPT disk.",
        no_room: why => `There's room for ${Format.bytes(why.have_bytes)}. Mars needs ${Format.bytes(why.need_bytes)}.`,
        cant_shrink_fs: why => `A ${why.fs} file system can't be shrunk.`,
        cant_shrink_encrypted: () => "An encrypted partition can't be shrunk.",
        cant_shrink_lvm: () => "An LVM volume can't be shrunk.",
        btrfs_multi_device: () => "This Btrfs file system spans more than one disk.",
        btrfs_duplicate_fsid: () => "Two Btrfs file systems here share one ID.",
        linux_hibernated: () => "The other Linux is hibernated. Start it and shut it down.",
        linux_unclean: () => "The other Linux didn't shut down cleanly. Start it and shut it down.",
        foreign_xbootldr: () => "Another system's start-up partition is in the way.",
        name_collision: () => "Another system here already uses the name Mars.",
        shrink_not_checked: () => "Check it first.",
        hybrid_mbr: () => "This disk's partition table mixes the old and new layouts, so Mars can't change it safely.",
        damaged_gpt: () => "This disk's partition table is damaged. Repair it from the other system first.",
        no_table: () => "This disk has no partition table. Erase it to put Mars on it.",
        dynamic_disk: () => "Windows made this a dynamic disk, which Mars can't change.",
        nvram_not_writable: () => "The computer's firmware won't take a new start-up entry, so Mars can't go beside another system here.",
        on_battery: () => "Connect the charger. Making room needs mains power.",
        shrink_check_failed: why => `${why.device} has errors. Repair it from its own system first.`,
        shrink_check_stale: () => "This partition changed since it was checked. Check it again."
    })

    readonly property var refused: ({
        disconnected: "The installer stopped answering. Waiting for it to come back…",
        bad_message: "The installer didn't understand that.",
        hello_first: "The installer isn't ready yet.",
        unknown_role: "The installer didn't understand that.",
        proto_mismatch: "This window and the installer don't match. Write the USB stick again.",
        not_controller: "Another window is installing Mars.",
        wrong_state: "That can't be done now.",
        busy: "The installer is busy. Try again in a moment.",
        disk_gone: "That disk is gone.",
        disk_changed: "The disk changed. Pick it again.",
        cant_read: "That disk can't be read.",
        stale_plan: "The disk changed. Go back and pick it again.",
        digest_mismatch: "The disk changed. Go back and pick it again.",
        typed_word_wrong: "That isn't the word.",
        bitlocker_ack_missing: "Tick that you have the BitLocker recovery key first.",
        bitlocker_ack_not_asked: "That can't be done now.",
        answers_missing: "Some answers are still missing.",
        answersMissingOf: names => `Still missing: ${names}.`,
        not_offered: "That isn't offered here.",
        step_failed: "A step failed.",
        wrong_secret: "That passphrase or recovery key doesn't open this disk.",
        mars_hibernated: "Mars is hibernated on this disk. Start Mars and shut it down first.",
        medium_unchecked: "The USB stick is still being checked. Try again in a moment.",
        medium_failed: "This USB stick is damaged. Write it again, or use another stick."
    })

    readonly property var unknown: ({
        refusal: code => `Mars can't use this (${code}).`,
        refused: code => `The installer can't do that now (${code}).`,
        error: code => `A step stopped (${code}).`,
        problem: code => `That answer can't be used (${code}).`
    })

    readonly property var undoPoints: ({
        update: when => `Before the update of ${when}`,
        install: when => `Before apps were added, ${when}`,
        remove: when => `Before apps were removed, ${when}`,
        undid: when => `Before you undid it, ${when}`
    })

    readonly property var jobs: ({
        running: {
            fix_startup: "Fixing start-up…",
            undo_to_snapshot: "Setting up the undo…",
            reinstall_keep_files: "Reinstalling Mars…"
        },
        done: {
            fix_startup: "Start-up is fixed",
            undo_to_snapshot: "The undo is set up",
            reinstall_keep_files: "Mars is reinstalled"
        },
        doneLines: {
            fix_startup: "Restart, then take out the USB stick when the screen goes dark.",
            undo_to_snapshot: "It happens the next time this computer starts. Restart, then take out the USB stick when the screen goes dark.",
            reinstall_keep_files: "Your files and accounts are where they were. Restart, then take out the USB stick when the screen goes dark."
        },
        failed: {
            fix_startup: "Couldn't fix start-up",
            undo_to_snapshot: "Couldn't set up the undo",
            reinstall_keep_files: "Couldn't reinstall Mars"
        }
    })

    readonly property var problems: ({
        empty: "Fill this in.",
        too_long: "That's too long.",
        bad_first_character: "Start with a small letter.",
        bad_character: "Small letters, digits, - and _ only.",
        control_character: "That has a character that can't be used.",
        reserved: "That name is taken by the system. Pick another.",
        hyphen_at_edge: "Don't start or end with -.",
        empty_label: "That name has an empty part.",
        label_too_long: "A part of that name is too long.",
        unknown_layout: "That layout isn't on this USB stick.",
        unknown_keymap: "That layout isn't on this USB stick.",
        unknown_locale: "That language isn't on this USB stick.",
        unknown_zone: "That place isn't known.",
        unknown_theme: "That look isn't on this USB stick.",
        mismatch: "They don't match.",
        weak: "That passphrase is weak.",
        untypable: "Some characters can't be typed at the start screen.",
        keyboard_first: "Pick a keyboard first.",
        user_first: "Set up the account first.",
        unknown_version: "That key couldn't be saved.",
        no_device: "That key couldn't be saved.",
        no_keys: "That key couldn't be saved.",
        too_many_keys: "That key couldn't be saved.",
        key_code_out_of_range: "That key couldn't be saved.",
        modifier_last: "That key couldn't be saved.",
        key_before_last: "That key couldn't be saved.",
        not_connected: "This computer isn't connected to Wi-Fi."
    })

    readonly property var contents: ({
        luks: "Encrypted partition",
        bit_locker: "BitLocker drive",
        raid_member: "RAID member",
        firmware_raid_member: "RAID member",
        lvm_member: "LVM volume",
        unknown: "Unknown data",
        swap: "Swap"
    })

    function refusal(why: var): string {
        const say = refusals[why?.code ?? ""]
        return say ? say(why) : unknown.refusal(why?.code ?? "")
    }
    function replyWords(reply: var): string {
        const no = reply?.refused ?? {}
        if (no.code === "disk_refused")
            return refusal(no.why)
        if (no.code === "answer_rejected")
            return problemWords(no.problems ?? [])
        if (no.code === "step_failed")
            return errorLine({ code: no.error })
        if (no.code === "answers_missing" && (no.needs ?? []).length > 0)
            return refused.answersMissingOf(no.needs.map(need => needs[need.kind ?? need.need] ?? need.kind ?? need.need).join(", "))
        const said = refused[no.code ?? ""]
        return typeof said === "string" ? said : unknown.refused(no.code ?? "")
    }
    function problemWords(codes: var): string {
        return codes.map(code => problems[code] ?? unknown.problem(code)).filter((line, at, all) => all.indexOf(line) === at).join(" ")
    }
    function contentsName(part: var): string {
        if (part?.system?.name)
            return part.system.name
        const inside = part?.contents ?? {}
        if (inside.kind === "filesystem")
            return inside.label ? inside.label : `${inside.fs} ${InstallerWords.disk.unnamed.toLowerCase()}`
        return contents[inside.kind ?? "unknown"] ?? contents.unknown
    }
    function errorLine(failure: var): string {
        return errors[failure?.code ?? ""] ?? unknown.error(failure?.code ?? "")
    }
    function stepLine(step: string): string {
        const when = steps[step ?? ""]
        return when ? `It stopped ${when}.` : ""
    }
    function change(change: var): string {
        const say = changes[change?.t ?? ""]
        return say ? say(change) : ""
    }
    function effectLine(effect: var): string {
        return effects[effect?.t ?? ""] ?? ""
    }
    function checkLine(check: string): string {
        return check !== "" ? `The check of ${checks[check] ?? check} failed.` : ""
    }
    function failureLine(failure: var): string {
        return [errorLine(failure), stepLine(failure?.step ?? ""), checkLine(failure?.detail?.check ?? ""), effectLine(failure?.disk_effect)]
            .filter(text => text !== "").join(" ")
    }
    function undoPointTitle(point: var): string {
        const when = Format.longDateTime(new Date(point.when * 1000))
        const say = undoPoints[point.kind] ?? undoPoints.update
        return say(when)
    }
    function kernelLine(kernel: string): string {
        return `Kernel ${kernel}`
    }
}
