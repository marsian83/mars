pragma ComponentBehavior: Bound
import QtQuick

EnrolStage {
    id: enrolView

    required property FingerprintPage owner
    readonly property var liveEnrol: owner.enrol
    property var enrol: null
    property bool ended: false
    readonly property bool canRetry: !!enrol?.failure?.retry
    readonly property bool swipes: owner.swipes
    readonly property bool stoppable: phase === "starting" || phase === "authorizing" || phase === "scanning" || (failed && canRetry)
    property bool saving: false
    property bool refused: false
    readonly property Enrolment enrolment: Enrolment {
        enrol: enrolView.enrol
        swipes: enrolView.swipes
        share: enrolView.share
    }

    function follow(): void {
        if (!liveEnrol) {
            ended = enrol !== null
            return
        }
        const fresh = ended
        enrol = liveEnrol
        ended = false
        if (fresh)
            Qt.callLater(enrolView.settle)
    }
    function answer(typed: string): var {
        return owner.nameAnswered(enrol.slot, typed !== "" ? typed : enrolment.defaultName)
    }
    function saveName(): void {
        if (saving || !enrol)
            return
        const typed = nameField.text.trim()
        saving = true
        refused = false
        enrolment.save(typed, answer(typed))
    }
    function nameByDefault(): void {
        if (saving || !enrol)
            return
        nameField.clear()
        saving = true
        refused = false
        enrolment.finishByDefault(answer(""))
    }
    function leave(): void {
        if (phase === "naming")
            nameByDefault()
        else if (stoppable || failed)
            owner.stopEnrol()
    }
    function focusName(): void {
        if (phase === "naming")
            nameField.focusField()
    }

    touches: enrol?.touches ?? 0
    done: enrol?.done ?? 0
    phase: enrol?.phase ?? ""
    reading: !!enrol?.reading
    heading: enrolment.heading
    message: enrolment.naming ? "Give it a name you’ll recognise." : enrolment.message

    onLiveEnrolChanged: follow()
    Component.onCompleted: {
        follow()
        forceActiveFocus()
    }
    Keys.onEscapePressed: event => {
        event.accepted = true
        leave()
    }

    onPhaseChanged: {
        if (phase !== "naming")
            return
        nameField.clear()
        refused = false
        Qt.callLater(enrolView.focusName)
    }

    Connections {
        target: enrolView.owner
        function onNamed(slot: string, ok: bool): void {
            if (slot !== enrolView.enrol?.slot)
                return
            enrolView.saving = false
            enrolView.refused = !ok
        }
    }

    naming: [
        Field {
            id: nameField
            objectName: "fingerprint.enrol.name"
            width: parent ? parent.width : 0
            placeholder: enrolView.enrol?.default_name ?? ""
            maxLength: Tokens.fingerprintNameMost
            error: enrolView.refused
            onEdited: enrolView.refused = false
            onAccepted: enrolView.saveName()
        },
        Item { width: 1; height: Tokens.gap },
        NameSuggestions {
            names: enrolView.owner.fingerprint.suggestions ?? []
            onPicked: name => {
                nameField.setText(name)
                enrolView.refused = false
                nameField.focusField()
            }
        }
    ]

    Button {
        objectName: "fingerprint.enrol.cancel"
        visible: enrolView.stoppable
        filled: true
        text: "Cancel"
        onClicked: enrolView.owner.stopEnrol()
    }
    Button {
        objectName: "fingerprint.enrol.save"
        visible: enrolView.phase === "naming"
        kind: "primary"
        text: "Save"
        enabled: !enrolView.saving
        onClicked: enrolView.saveName()
    }
    Button {
        objectName: enrolView.canRetry ? "fingerprint.enrol.retry" : "fingerprint.enrol.done"
        visible: enrolView.failed
        kind: "primary"
        text: enrolView.canRetry ? "Try again" : "Done"
        enabled: !enrolView.owner.startingEnrol
        onClicked: enrolView.canRetry ? enrolView.owner.startEnrol() : enrolView.owner.stopEnrol()
    }
}
