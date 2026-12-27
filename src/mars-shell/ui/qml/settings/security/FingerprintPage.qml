pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: fingerprintPage

    readonly property bool seen: visible
    readonly property var fingerprint: fingerprintTopic.data
    readonly property bool known: !!fingerprint.read
    readonly property string reader: fingerprint.reader ?? ""
    readonly property var prints: fingerprint.prints ?? []
    readonly property int most: fingerprint.most ?? 0
    readonly property bool full: most > 0 && prints.length >= most
    readonly property var enrol: fingerprint.enrol ?? null
    readonly property bool enrolling: enrol !== null
    readonly property var removing: fingerprint.removing ?? []
    readonly property bool removingAny: removing.length > 0
    readonly property var changing: fingerprint.changing ?? []
    readonly property bool swipes: fingerprint.scan === "swipe"
    readonly property Menu menu: pageMenu
    readonly property DriverChanges drivers: driverChanges
    readonly property string driverDevice: fingerprint.usb ? `usb:${fingerprint.usb}` : ""
    readonly property string driverRow: {
        const reader = drivers.deviceOf(driverDevice)
        return (reader?.card ? reader.heading : reader?.name) ?? ""
    }
    readonly property var driverChoices: drivers.deviceOf(driverDevice)?.choices ?? []
    readonly property var driverOffer: driverChoices.find(choice => choice.action === "install") ?? null
    property bool removingAll: false
    property string renamingSlot: ""
    property string enrolledSlot: ""
    property string landOn: ""
    property bool landing: false
    readonly property bool startingEnrol: starting.running
    signal named(string slot, bool ok)

    function startEnrol(): void {
        showFailure("", "")
        starting.run("", done => Core.call("fingerprint.enrol", {}, (ok, reply) => {
            done(ok, reply)
            fingerprintPage.enrolAnswered(ok, reply)
        }))
    }
    function enrolAnswered(ok: bool, reply: var): void {
        if (!ok && reply.code !== "canceled" && !enrolling)
            showFailure("fingerprint.enrol", Format.failure(reply))
    }
    function stopEnrol(): void {
        run("fingerprint.enrol_stop", {}, null)
    }
    function nameAnswered(slot: string, shownName: string): var {
        return replyCallback("fingerprint.naming", ok => {
            fingerprintPage.named(slot, ok)
            if (ok)
                fingerprintPage.reveal(shownName)
        })
    }
    function beginRename(row: PrintRow): void {
        if (!row || renameEdit.editing)
            return
        showFailure("", "")
        renamingSlot = row.key
        renameEdit.row = row
        renameEdit.byKeys = fingerprintPage.byKeys
        renameEdit.begin(row.name)
    }
    function rename(text: string): var {
        runFor("fingerprint.rename", "fingerprint.name", { slot: renamingSlot, name: text.trim() }, (ok, reply) => renameEdit.resolve(ok ? "" : Format.failure(reply)))
        return null
    }
    function forgetNameFailure(): void {
        if (failedThing === "fingerprint.rename")
            showFailure("", "")
    }
    function remove(slot: string): void {
        showFailure("", "")
        run("fingerprint.remove", { slot: slot }, null)
    }
    function removeAll(): void {
        showFailure("", "")
        removingAll = true
        run("fingerprint.remove_all", {}, () => fingerprintPage.removingAll = false)
    }

    Topic { id: fingerprintTopic; name: fingerprintPage.seen ? "fingerprint" : "" }
    Topic {
        name: fingerprintPage.seen ? "fingerprint.events" : ""
        onEvent: (name, data) => {
            if (name === "fingerprint.touched" && views.current)
                views.current.touched(!!data.good)
        }
    }
    onSeenChanged: {
        if (!seen)
            showFailure("", "")
    }
    onEnrolChanged: {
        if (enrol?.slot)
            enrolledSlot = enrol.slot
    }
    onEnrollingChanged: {
        landOn = enrolling ? "" : enrolledSlot
        landing = !enrolling
        if (!enrolling)
            enrolledSlot = ""
        views.show(enrolling ? "enrol" : "list", enrolling ? 1 : -1)
    }

    InFlight { id: starting }

    aside: [
        Menu { id: pageMenu },
        DriverChanges {
            id: driverChanges
            shown: fingerprintPage.seen && fingerprintPage.reader === "no-driver"
            offered: fingerprintPage.driverOffer !== null
            onAsked: fingerprintPage.showFailure("", "")
            onFailed: problem => fingerprintPage.showFailure("drivers.job", problem)
        }
    ]
    listShown: fingerprintPage.known

    InlineEdit {
        id: renameEdit
        property bool byKeys: false
        textAlign: 0
        maxLength: Tokens.fingerprintNameMost
        commit: text => fingerprintPage.rename(text)
        onDone: {
            fingerprintPage.forgetNameFailure()
            if (renameEdit.byKeys && !renameEdit.wasLeft)
                renameEdit.row?.takeKeys()
        }
    }

    SlideStack {
        id: views
        width: parent ? parent.width : 0
        page: Component {
            FingerprintView {
                owner: fingerprintPage
            }
        }
    }
}
