pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: strips

    required property Composer composer
    required property LinkPreview preview

    ComposeStrip {
        visible: strips.composer.replying !== null && strips.composer.attachment === ""
        width: strips.width
        closeTip: "Don't reply to it"
        onClosed: strips.composer.replying = null
        StripWords {
            width: parent.width
            readonly property var about: strips.composer.replying
            readonly property string whom: about?.me ? "You" : about?.name || "them"
            heading: about === null ? "" : about.groupName ? `Replying to ${whom} · ${about.groupName}` : `Replying to ${whom}`
            line: strips.composer.replying ? strips.composer.replying.text ?? "" : ""
        }
    }
    ComposeStrip {
        visible: strips.preview.shown !== null
        width: strips.width
        closeTip: "Send it without the preview"
        onClosed: strips.preview.turnOff()
        Row {
            width: parent.width
            spacing: Tokens.pad
            RoundImage {
                visible: (strips.preview.shown?.thumb ?? "") !== ""
                width: visible ? Tokens.composeThumb : 0
                height: width
                radius: Tokens.small
                source: Tokens.fileUrl(strips.preview.shown?.thumb)
            }
            StripWords {
                width: parent.width - x
                heading: strips.preview.shown?.title ?? ""
                line: strips.preview.shown?.description || strips.preview.shown?.url || ""
                headingRole: "strong"
            }
        }
    }
    Repeater {
        model: strips.composer.held
        ComposeFile {
            required property string modelData
            width: strips.width
            path: modelData
            onClosed: strips.composer.letGo(modelData)
        }
    }
    ComposeStrip {
        visible: strips.composer.editing !== null
        width: strips.width
        closeTip: "Leave it as it is"
        onClosed: strips.composer.stepBack()
        StripWords {
            width: parent.width
            heading: "Editing your message"
            line: strips.composer.editing ? strips.composer.editing.text ?? "" : ""
        }
    }
    ComposeStrip {
        visible: strips.composer.recording
        width: strips.width
        closeTip: "Drop it"
        onClosed: strips.composer.endRecording(false)
        Row {
            spacing: Tokens.gap
            Txt {
                text: "●"
                color: Theme.red
            }
            Txt {
                num: true
                text: `Recording ${Format.clock(strips.composer.recordedSeconds)}`
            }
        }
    }
}
