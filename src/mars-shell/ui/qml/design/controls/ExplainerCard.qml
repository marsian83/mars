pragma ComponentBehavior: Bound
import QtQuick

TipWindow {
    id: explainer

    required property Item explained
    required property bool wanted
    required property string heading
    required property string text
    property Component demo: null
    property var choice: null
    property bool opened: false

    function dismiss(): void {
        opened = false
    }

    onWantedChanged: {
        if (wanted) {
            delay.restart()
            return
        }
        delay.stop()
        opened = false
    }

    owner: explained
    anchorRect: opened ? Tip.boxAround(explained) : Qt.rect(0, 0, 0, 0)
    shift: 0
    shown: opened && ownerShown
    width: Math.ceil(card.width)
    height: Math.ceil(card.height)

    Connections {
        target: explainer.opened ? explainer.explained.Window.window : null
        function onAfterAnimating(): void {
            const now = Tip.boxAround(explainer.explained)
            if (now.x !== explainer.anchorRect.x || now.y !== explainer.anchorRect.y)
                explainer.dismiss()
        }
    }
    Timer {
        id: delay
        interval: Tokens.explainerHoverMs
        onTriggered: explainer.opened = explainer.wanted
    }
    GlassFace {
        id: card
        width: Tokens.explainerWidth
        height: words.height + 2 * Tokens.explainerPad
        radius: Tokens.card
        ground: 1

        Column {
            id: words
            x: Tokens.explainerPad
            y: Tokens.explainerPad
            width: card.width - 2 * Tokens.explainerPad
            spacing: Tokens.explainerGap

            Txt {
                width: parent.width
                role: "strong"
                wrapMode: Text.Wrap
                text: explainer.heading
            }
            Txt {
                width: parent.width
                role: "sub"
                wrapMode: Text.Wrap
                visible: text !== ""
                text: explainer.text
            }
            Loader {
                width: parent.width
                height: Tokens.explainerDemoHeight
                visible: explainer.demo !== null
                active: explainer.demo !== null && explainer.opened
                sourceComponent: explainer.demo
                onLoaded: if (explainer.choice !== null) item.choice = Qt.binding(() => explainer.choice)
            }
        }
    }
}
