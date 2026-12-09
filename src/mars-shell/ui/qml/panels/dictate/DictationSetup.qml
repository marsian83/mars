pragma ComponentBehavior: Bound
import QtQuick

EmptyState {
    id: page

    required property var told
    readonly property DictationState dictation: DictationState {
        setup: page.told
    }

    glyph: Tokens.glyphTranscript
    picture: dictation.installing ? (dictation.share >= 0 ? ring : spinner) : null
    tone: dictation.troubled ? "danger" : "empty"
    text: dictation.words
    actions: Button {
        visible: page.dictation.action !== ""
        kind: page.dictation.installing ? "plain" : "primary"
        text: page.dictation.action
        onClicked: page.dictation.act()
    }

    Component {
        id: ring
        ProgressRing { progress: page.dictation.share }
    }
    Component {
        id: spinner
        Spinner { spinning: true }
    }
}
