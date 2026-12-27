pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: list

    required property FingerprintPage owner
    readonly property var fingerprint: owner.fingerprint
    readonly property bool ready: owner.reader === "ready"
    readonly property bool hasPrints: owner.prints.length > 0
    readonly property list<string> slots: owner.prints.map(print => print.slot)
    readonly property string adminUnavailable: fingerprint.admin_prompts_unavailable ?? ""
    readonly property bool adminOn: !!fingerprint.admin_prompts
    readonly property bool adminUsable: hasPrints || adminOn
    readonly property bool switchesShown: ready || adminOn
    readonly property bool addable: !owner.full && !owner.removingAny && !owner.removingAll && !owner.startingEnrol
    readonly property var offer: owner.driverOffer
    readonly property string owned: fingerprint.owner ? `, for ${fingerprint.owner} only` : ""

    function readerWords(): string {
        if (owner.reader === "no-driver" && offer !== null)
            return "The standard driver doesn’t support this reader."
        if (owner.reader === "no-driver")
            return "This reader has no Linux driver yet."
        if (owner.reader === "not-installed")
            return "The fingerprint service isn’t installed yet. It comes with the next Mars update."
        return "The fingerprint reader isn’t connected."
    }
    function readerNote(): string {
        if (owner.reader !== "no-driver")
            return ""
        return [fingerprint.maker ?? "", fingerprint.usb ? `USB ${fingerprint.usb}` : ""].filter(part => part !== "").join(", ")
    }
    function land(): void {
        if (!owner.landing)
            return
        owner.landing = false
        list.forceActiveFocus()
        focusLanded()
    }
    function focusLanded(): void {
        if (owner.landOn === "" || !list.activeFocus)
            return
        for (let at = 0; at < printRows.count; ++at) {
            const row = printRows.itemAt(at) as PrintRow
            if (row?.key === owner.landOn) {
                owner.landOn = ""
                if (owner.byKeys)
                    row.takeKeys()
                return
            }
        }
    }
    function removeAll(row: Item): void {
        const count = owner.prints.length
        const counted = count === 1 ? "" : `${count} `
        const page = owner
        page.menu.confirm(row, "Remove all", `Remove all ${counted}fingerprints? You’ll unlock with your password.`,
                          () => page.removeAll())
    }

    width: parent ? parent.width : 0
    onSlotsChanged: order.follow(slots)
    Component.onCompleted: {
        order.follow(slots)
        Qt.callLater(list.land)
    }

    KeyOrder { id: order }

    component UseSwitch: SwitchRow {
        id: useSwitch
        values: list.fingerprint
        act: (change, done) => list.owner.run("fingerprint.set", change, done)
        enabled: list.hasPrints && list.owner.changing.length === 0
        busy: list.owner.changing.includes(useSwitch.key)
    }

    SettingsGroup {
        visible: !list.ready
        SettingsRow {
            title: "Fingerprint reader"
            sub: list.readerWords()
            leadControl: Component {
                FingerprintMark { size: Tokens.printRowMark }
            }
        }
    }
    PageNote {
        visible: !list.ready && text !== ""
        topPadding: Tokens.pad
        text: list.readerNote()
    }
    PageNote {
        visible: list.owner.drivers.jobNotice !== ""
        topPadding: Tokens.pad
        text: list.owner.drivers.jobNotice
    }

    Gap { visible: !list.ready && list.offer !== null }
    SettingsGroup {
        visible: !list.ready && list.offer !== null
        SettingsRow {
            id: offerRow
            readonly property string stage: list.owner.drivers.stageOf(list.owner.driverDevice, list.offer?.id ?? "")
            objectName: "fingerprint.driver"
            title: "A driver is available"
            sub: stage !== "" ? stage : list.offer?.label ?? ""
            trail: Component {
                DriverButton {
                    changes: list.owner.drivers
                    device: list.owner.driverDevice
                    choice: list.offer ?? ({})
                }
            }
        }
        SettingsRow {
            title: "Drivers"
            lead: Tokens.glyphChip
            chevron: true
            clickable: true
            onClicked: list.owner.run("settings.open", { page: "drivers", row: list.owner.driverRow }, null)
        }
    }

    EmptyState {
        visible: list.ready && !list.hasPrints
        heading: "Unlock with your fingerprint"
        text: `Touch the reader instead of typing your password. Fingerprints are kept on this computer${list.owned}.`
        picture: Component {
            QuietPrint {}
        }
        actions: Button {
            objectName: "fingerprint.invite.add"
            kind: "primary"
            text: "Add a fingerprint"
            enabled: !list.owner.startingEnrol
            onClicked: list.owner.startEnrol()
        }
    }

    Header { text: "Fingerprints"; first: true; visible: list.ready && list.hasPrints }
    SettingsGroup {
        visible: list.ready && list.hasPrints
        Repeater {
            id: printRows
            model: order
            onItemAdded: (index, item) => {
                if ((item as PrintRow)?.key === list.owner.landOn)
                    Qt.callLater(list.focusLanded)
            }
            PrintRow {
                owner: list.owner
            }
        }
        SettingsRow {
            objectName: "fingerprint.add"
            title: "Add a fingerprint"
            lead: Tokens.glyphPlus
            clickable: list.addable
            enabled: list.addable
            sub: list.owner.full ? `You can add up to ${list.owner.most}. Remove one to add another.` : ""
            onClicked: list.owner.startEnrol()
        }
    }

    Header { text: "Use your fingerprint to"; above: Tokens.groupGap; visible: list.switchesShown }
    SettingsGroup {
        visible: list.switchesShown
        UseSwitch {
            objectName: "fingerprint.unlock"
            visible: list.ready
            key: "unlock"
            title: "Unlock the screen"
            sub: list.hasPrints ? "Touch the reader on the lock screen" : "Add a fingerprint first"
        }
        UseSwitch {
            objectName: "fingerprint.admin_prompts"
            key: "admin_prompts"
            title: "Approve administrator prompts"
            sub: !list.adminUsable ? "Add a fingerprint first"
               : list.adminUnavailable !== "" ? list.adminUnavailable
               : "Instead of typing your password when Mars asks for it"
            subError: list.adminUsable && list.adminUnavailable !== ""
            enabled: list.adminUsable && list.adminUnavailable === "" && list.owner.changing.length === 0
        }
    }

    Gap { visible: list.ready && list.hasPrints }
    SettingsGroup {
        visible: list.ready && list.hasPrints
        SettingsRow {
            id: removeAllRow
            objectName: "fingerprint.remove_all"
            title: "Remove all fingerprints"
            destructive: true
            clickable: !list.owner.removingAny && !list.owner.removingAll
            busy: list.owner.removingAll
            onClicked: list.removeAll(removeAllRow)
        }
    }
}
