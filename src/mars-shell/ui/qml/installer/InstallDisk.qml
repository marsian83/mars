pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var disks: flow.disks
    readonly property var disk: disks.find(entry => entry.id === flow.diskId) ?? null
    readonly property string size: disk ? Format.bytes(disk.size_bytes) : ""
    readonly property var options: disk ? optionsOf(disk) : []
    readonly property var option: options.find(entry => entry.id === flow.option) ?? null
    readonly property var checked: option?.kind === "shrink" ? flow.state.shrink_checks?.[`${disk.id}/${option.part.number}`] ?? ({}) : ({})
    readonly property bool needsCheck: option?.kind === "shrink" && option.offer.needs_check && checked.state !== "done"
    readonly property real keepLeast: checked.state === "done" ? checked.min_keep_bytes : option?.offer?.min_keep_bytes ?? 0
    readonly property real keepMost: checked.state === "done" ? checked.max_keep_bytes : option?.offer?.max_keep_bytes ?? 0
    readonly property real marsLeast: option?.kind === "shrink" ? option.part.size_bytes - keepMost : 0
    readonly property real marsMost: option?.kind === "shrink" ? option.part.size_bytes - keepLeast : 0

    function usable(availability: var): bool {
        return availability?.state === "available"
    }
    function hasRoom(entry: var): bool {
        return usable(entry.whole) || (entry.beside ?? []).some(offer => usable(offer.availability))
    }
    function partitionNumbered(entry: var, number: int): var {
        return (entry.partitions ?? []).find(part => part.number === number) ?? ({ number: number, size_bytes: 0 })
    }
    function lostNames(entry: var): string {
        const named = (entry.partitions ?? []).filter(part => part.system?.name).map(part => part.system.name)
        return named.filter((name, at) => named.indexOf(name) === at).join(", ")
    }
    function optionsOf(entry: var): var {
        const found = []
        for (const offer of entry.beside ?? []) {
            const open = usable(offer.availability)
            if (offer.kind === "shrink") {
                const part = partitionNumbered(entry, offer.partition)
                const name = InstallerCodeWords.contentsName(part)
                found.push({ id: `shrink:${offer.partition}`, kind: "shrink", offer: offer, part: part, name: name, usable: open,
                             title: InstallerWords.disk.beside(name),
                             sub: open ? InstallerWords.disk.besideSub(name) : InstallerCodeWords.refusal(offer.availability.why) })
            } else {
                found.push({ id: `free:${offer.region.start_bytes}`, kind: "free_space", offer: offer, usable: open,
                             title: InstallerWords.disk.free,
                             sub: open ? InstallerWords.disk.freeSub(Format.bytes(offer.region.size_bytes)) : InstallerCodeWords.refusal(offer.availability.why) })
            }
        }
        const whole = usable(entry.whole)
        found.push({ id: "whole", kind: "whole", usable: whole, title: InstallerWords.disk.whole,
                     sub: whole ? InstallerWords.disk.wholeSub(lostNames(entry), Format.bytes(entry.size_bytes)) : InstallerCodeWords.refusal(entry.whole?.why) })
        return found
    }
    function settleChoice(): void {
        if (!disk) {
            const best = disks.find(entry => !entry.removable && hasRoom(entry)) ?? disks.find(entry => hasRoom(entry)) ?? disks[0]
            if (!best)
                return
            flow.diskId = best.id
        }
        if (!option || !option.usable) {
            const open = options.find(entry => entry.usable)
            pickOption(open ? open.id : "")
        }
    }
    function pickDisk(id: string): void {
        flow.diskId = id
        flow.option = ""
        settleChoice()
    }
    function pickOption(id: string): void {
        if (id === flow.option && flow.marsBytes > 0)
            return
        flow.option = id
        flow.setProblem(step, "")
        const chosen = options.find(entry => entry.id === id)
        if (chosen?.kind === "shrink")
            flow.marsBytes = settledSize((marsLeast + marsMost) / 2)
        else if (chosen?.kind === "free_space")
            flow.marsBytes = chosen.offer.region.size_bytes
        else
            flow.marsBytes = disk ? disk.size_bytes : 0
    }
    function settledSize(bytes: real): real {
        const step = Tokens.installerDiskStepBytes
        return Math.max(marsLeast, Math.min(marsMost, Math.round(bytes / step) * step))
    }
    function kindOf(chosen: var): var {
        if (chosen.kind === "shrink")
            return { kind: "shrink", partition: chosen.part.number, keeps_bytes: chosen.part.size_bytes - flow.marsBytes }
        if (chosen.kind === "free_space")
            return { kind: "free_space", region: chosen.offer.region }
        return { kind: "whole" }
    }
    function barParts(): var {
        if (!disk || !option)
            return []
        const mars = { name: InstallerWords.disk.mars, value: flow.marsBytes, text: Format.bytes(flow.marsBytes), look: "strong" }
        if (option.kind === "whole")
            return [mars]
        const kept = option.kind === "shrink" ? option.part.number : -1
        const rest = (disk.partitions ?? []).filter(part => part.number !== kept).reduce((sum, part) => sum + part.size_bytes, 0)
        const other = { name: InstallerWords.disk.other, value: rest, text: Format.bytes(rest), look: "plain" }
        if (option.kind === "free_space")
            return [other, mars]
        const left = option.part.size_bytes - flow.marsBytes
        return [{ name: option.name, value: left, text: Format.bytes(left), look: "medium" }, mars, other]
    }
    function roomOf(items: list<Item>, gap: real): real {
        return items.reduce((sum, item) => item.visible ? sum + item.height + gap : sum, 0)
    }
    function chooseDiskFrom(button: Item): void {
        flow.menu.under(button, disks.map(entry => [`${entry.model} · ${Format.bytes(entry.size_bytes)}`, () => page.pickDisk(entry.id),
                                                    entry.id === flow.diskId ? "checked" : "unchecked"]),
                        InstallerWords.disk.pick)
    }

    title: InstallerWords.disk.title
    line: disks.length === 1 && disk ? InstallerWords.disk.oneDisk(disk.model, size)
        : disks.length > 1 ? InstallerWords.disk.manyDisks(disks.length)
        : flow.scanned ? InstallerWords.disk.noDisks : InstallerWords.disk.scanning
    nextEnabled: !!option && option.usable && !needsCheck && Engine.connected
    nextWhy: option && !option.usable ? option.sub : needsCheck ? InstallerWords.disk.check(option.name) : ""
    first: options.length > 0 ? optionList : null
    focusAt: first

    onDisksChanged: settleChoice()
    onMarsLeastChanged: if (option?.kind === "shrink") flow.marsBytes = settledSize(flow.marsBytes)
    onMarsMostChanged: if (option?.kind === "shrink") flow.marsBytes = settledSize(flow.marsBytes)
    Component.onCompleted: settleChoice()
    onProceeded: {
        flow.bitlockerTick = false
        flow.request(step, "plan", Object.assign({ disk: disk.id, sequence: disk.sequence ?? 0, encrypt: flow.encrypt }, kindOf(option)), "confirm")
    }

    Column {
        id: body
        width: page.bodyWidth
        spacing: Tokens.gap

        Button {
            id: diskButton
            visible: page.disks.length > 1
            glyph: Tokens.glyphDrive
            text: page.disk ? `${page.disk.model} · ${page.size}` : InstallerWords.disk.pick
            Accessible.name: `${InstallerWords.disk.pick}: ${text}`
            onClicked: page.chooseDiskFrom(diskButton)
        }
        SplitBar {
            id: splitBar
            width: parent.width
            visible: parts.length > 0
            parts: page.barParts()
        }
        InstallOptionList {
            id: optionList
            entries: page.options
            chosen: page.flow.option
            name: page.title
            maxHeight: page.bodyHeight - page.roomOf([diskButton, splitBar, checkRow, settings, problemLine], body.spacing)
            titleOf: entry => entry.title
            subOf: entry => entry.sub
            usableOf: entry => entry.usable
            noteOf: entry => entry.usable ? "" : entry.sub
            onChose: entry => page.pickOption(entry.id)
            onEntered: page.proceed()
        }
        Row {
            id: checkRow
            visible: page.needsCheck
            spacing: Tokens.gap
            Button {
                id: checkButton
                filled: true
                text: page.checked.state === "running" ? InstallerWords.disk.checking : InstallerWords.disk.check(page.option?.name ?? "")
                enabled: page.checked.state !== "running" && !page.busy
                onClicked: page.flow.request(page.step, "check_shrink", { disk: page.disk.id, sequence: page.disk.sequence ?? 0, partition: page.option.part.number }, "")
            }
            Spinner {
                anchors.verticalCenter: parent.verticalCenter
                visible: page.checked.state === "running"
                spinning: visible
            }
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                width: page.bodyWidth - checkButton.width - Tokens.gap
                role: page.checked.state === "failed" ? "danger" : "caption"
                wrapMode: Text.Wrap
                text: page.checked.state === "failed" ? InstallerCodeWords.refusal(page.checked.why) : InstallerWords.disk.checkSub(page.option?.name ?? "")
            }
        }
        Group {
            id: settings
            width: parent.width
            visible: page.options.length > 0

            SliderRow {
                visible: page.option?.kind === "shrink" && !page.needsCheck && page.marsMost > page.marsLeast
                title: InstallerWords.disk.size
                value: page.option?.kind === "shrink" ? InstallerWords.disk.sizeOf(Format.bytes(page.flow.marsBytes), page.option.name,
                                                                               Format.bytes(page.option.part.size_bytes - page.flow.marsBytes)) : ""
                focusable: true
                position: page.flow.marsBytes
                from: page.marsLeast
                to: page.marsMost
                step: Tokens.installerDiskStepBytes
                pageStep: Tokens.installerDiskPageBytes
                onSlid: at => page.flow.marsBytes = page.settledSize(at)
            }
            SwitchRow {
                title: InstallerWords.disk.encrypt
                sub: page.flow.encrypt ? InstallerWords.disk.encryptOn : InstallerWords.disk.encryptOff
                focusable: true
                key: "encrypt"
                values: ({ encrypt: page.flow.encrypt })
                act: (change, done) => {
                    page.flow.encrypt = change.encrypt
                    done(true, null)
                }
            }
        }
        Txt {
            id: problemLine
            width: parent.width
            visible: page.problem !== ""
            role: "danger"
            wrapMode: Text.Wrap
            text: page.problem
        }
    }
}
