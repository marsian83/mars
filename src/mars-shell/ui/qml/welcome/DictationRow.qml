pragma ComponentBehavior: Bound
import QtQuick

OptionalRow {
    id: dictationRow

    required property Welcome welcome
    required property bool watching
    readonly property var told: welcome.row("dictation")
    readonly property string rowState: told?.state ?? ""

    readonly property Topic setupTopic: Topic {
        name: dictationRow.told !== null && dictationRow.watching && !dictationRow.hidden ? "dictate.setup" : ""
    }
    readonly property DictationState dictation: DictationState {
        setup: dictationRow.setupTopic.data
    }

    visible: told !== null && !folded
    lead: Tokens.glyphTranscript
    title: "Dictation"
    done: rowState === "done"
    hidden: rowState === "hidden"
    hiddenWords: "Dictation hidden. It stays in Settings."
    sub: done ? told?.detail ?? "" : dictation.words
    subTone: dictation.troubled ? "danger" : ""
    action: dictation.installing ? stopping : dictation.action !== "" ? acting : null
    onHideAsked: welcome.hideRow("dictation")
    onUndone: welcome.unhideRow("dictation")

    readonly property Component acting: Component {
        Button {
            text: dictationRow.dictation.action
            onClicked: dictationRow.dictation.act()
        }
    }
    readonly property Component stopping: Component {
        Row {
            spacing: Tokens.controlGap
            ProgressRing {
                anchors.verticalCenter: parent.verticalCenter
                visible: dictationRow.dictation.share >= 0
                progress: dictationRow.dictation.share
            }
            Spinner {
                anchors.verticalCenter: parent.verticalCenter
                visible: dictationRow.dictation.share < 0
                spinning: visible
            }
            Button {
                anchors.verticalCenter: parent.verticalCenter
                text: dictationRow.dictation.action
                onClicked: dictationRow.dictation.act()
            }
        }
    }
}
