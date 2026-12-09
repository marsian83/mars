pragma ComponentBehavior: Bound
import QtQuick

OptionalRow {
    id: printRow

    required property Welcome welcome
    required property bool watching
    readonly property var told: welcome.row("fingerprint")
    readonly property string rowState: told?.state ?? ""
    readonly property var enrol: printTopic.data.enrol ?? null
    readonly property bool failed: enrolment.failed
    readonly property bool enrolling: enrol !== null && !failed
    readonly property int touches: enrol?.touches ?? 0
    readonly property real doneShare: touches > 0 ? (enrol?.done ?? 0) / touches : -1
    readonly property string idleWords: "Unlock and approve with a touch."
    property string trouble: ""

    readonly property Topic printTopic: Topic {
        name: printRow.told !== null && (printRow.welcome.isOpen && printRow.enrolling || printRow.watching && !printRow.hidden) ? "fingerprint" : ""
    }
    readonly property Enrolment enrolment: Enrolment {
        enrol: printRow.enrol
        swipes: printRow.printTopic.data.scan === "swipe"
        share: Math.max(0, printRow.doneShare)
        onNamingChanged: if (naming) finishByDefault(Core.logged("welcome: save the fingerprint"))
    }

    function start(): void {
        trouble = ""
        Core.call("fingerprint.enrol", {}, (ok, reply) => {
            if (!ok && reply.code !== "canceled" && printRow.enrol === null)
                printRow.trouble = Format.failure(reply)
        })
    }
    function stop(): void {
        Core.call("fingerprint.enrol_stop", {}, Core.logged("welcome: stop adding a fingerprint"))
    }
    function words(): string {
        if (done)
            return told?.detail ?? "Added."
        if (enrol === null)
            return trouble !== "" ? trouble : idleWords
        const said = failed || enrolment.message === "" ? enrolment.heading : enrolment.message
        return said !== "" ? said : idleWords
    }

    visible: told !== null && !folded
    lead: Tokens.glyphFingerprint
    title: "Fingerprint"
    done: rowState === "done"
    hidden: rowState === "hidden"
    hiddenWords: "Fingerprint hidden. It stays in Settings."
    sub: words()
    subTone: failed || trouble !== "" ? "danger" : ""
    leadControl: enrolling ? reader : null
    action: enrolling ? stopping : failed && !(enrol?.failure?.retry ?? false) ? null : adding
    onHideAsked: {
        if (enrol !== null)
            stop()
        welcome.hideRow("fingerprint")
    }
    onUndone: welcome.unhideRow("fingerprint")

    readonly property Component reader: Component {
        FingerprintMark {
            size: Tokens.leadIcon
            reading: !!printRow.enrol?.reading
        }
    }
    readonly property Component adding: Component {
        Button {
            text: printRow.failed ? "Try again" : "Add"
            onClicked: printRow.start()
        }
    }
    readonly property Component stopping: Component {
        Row {
            spacing: Tokens.controlGap
            ProgressRing {
                anchors.verticalCenter: parent.verticalCenter
                progress: printRow.doneShare
            }
            Button {
                anchors.verticalCenter: parent.verticalCenter
                text: "Cancel"
                onClicked: printRow.stop()
            }
        }
    }
}
