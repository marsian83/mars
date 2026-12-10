# mars-installer

Puts Mars on a disk from the ISO: the engine that reads and writes disks, and the front ends
that ask the questions.

## Words

**Engine**:
The one root process (`mars-installd`) that reads disks for an install and is the only thing
that writes to them. Front ends only show its state and send it requests.
_Avoid_: backend, daemon, server

**Front end**:
A program that draws the installer and talks to the engine: the graphical one, or the text one
on a console.
_Avoid_: client, UI, wizard

**Scan**:
What the engine knows about the machine and every disk it could install on, read without
writing anything.
_Avoid_: probe (one tool's reading of one partition), detection

**Live medium**:
The USB stick (or image) the ISO is running from. It is never offered as a target.
_Avoid_: boot disk, install media

**Whole-disk install**:
An install that erases the chosen disk and gives all of it to Mars.
_Avoid_: clean install, wipe install

**Beside**:
An install that keeps another system on the same disk (Windows, another Linux, or both).
_Avoid_: dual boot (only when talking to people), alongside, side by side

**Neighbour**:
The other system a beside install keeps.
_Avoid_: other OS, existing system

**Refusal**:
A reason the engine won't offer an install on a disk, found by the scan and shown before Review.
It comes as a code; the front end words it.
_Avoid_: error, blocker

**Plan**:
The exact set of changes an install would make to one disk: partitions to the sector, their new
ids, encryption, and what is lost. Nothing is written for a plan; a changed disk makes it stale.
_Avoid_: layout (the decided shape every plan follows), proposal

**Fingerprint**:
What identifies a disk between the scan and each write: its stable id, model, size, sector sizes
and a hash of its partition table as read. A write goes ahead only if the fingerprint is still
the one the plan was made for.
_Avoid_: disk id (only the stable name part), signature

**Digest**:
The hash of a plan together with its disk's fingerprint. Confirm names it, so what was reviewed
is what gets written.
_Avoid_: plan hash, checksum

**Lost list**:
Everything a plan erases or changes, named by what it is (Windows 11, an encrypted partition,
unknown data), shown on Review.
_Avoid_: warnings, summary

**Typed word**:
The word a destructive plan asks the person to type before Confirm (`ERASE`, `SHRINK`), checked
by the engine.
_Avoid_: confirmation code, magic word

**Controller**:
The one connection whose commands the engine runs. Another front end becomes it by asking
(`take_control`).
_Avoid_: master, owner, active client

**Watcher**:
A connected front end that is not the controller: it sees the state and sends nothing that
changes it.
_Avoid_: observer, read-only client

**Copy track**:
Format, the image copy and the disk keys: the steps that run while the person still answers
questions.
_Avoid_: background install, disk track

**Critical section**:
The time the engine can't be stopped without damage (the shrink); cancel is refused and the
front ends say so.
_Avoid_: point of no return (that is Confirm)

**Fixture**:
A file describing a made-up machine, its timings and any planned failure, served by the engine
in fixture mode so front ends can be built and tested without a disk.
_Avoid_: mock, demo mode

**Check scope**:
Which post-install checks run and how strictly: `Fresh` right after an install, where the
system must be exactly as written; `Repair` on a Mars that has been in use, where the checks
cover only what Fix startup is responsible for and allow what use and undo leave behind.
_Avoid_: lenient mode, relaxed checks
