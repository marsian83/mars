pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: keyPage

    required property Welcome welcome
    required property string key
    readonly property var about: welcome.about(key)
    readonly property bool tried: welcome.tried.includes(key)

    Item {
        id: hero
        x: Tokens.welcomeInset
        y: Tokens.welcomeHeroAbove
        width: keyPage.width - 2 * Tokens.welcomeInset
        height: Math.round(width / Tokens.welcomeHeroAspect)

        ShortcutDemo {
            anchors.fill: parent
            inputs: false
            binding: ({ combos: keyPage.about.hero, demo: keyPage.about.demo })
        }

        HoverHandler { cursorShape: Qt.PointingHandCursor }
        TapHandler {
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: keyPage.welcome.tryKey(keyPage.key)
        }
    }

    Column {
        id: words
        x: Tokens.welcomeInset
        y: hero.y + hero.height + Tokens.welcomeHeroTitleAbove
        width: hero.width
        spacing: Tokens.welcomeLineAbove

        Txt {
            role: "display"
            text: keyPage.about.title
        }
        Txt {
            width: parent.width
            role: "body"
            wrapMode: Text.Wrap
            text: keyPage.about.line
        }
    }

    Row {
        x: Tokens.welcomeInset
        y: Math.max(keyPage.height - Tokens.welcomeHeroTitleAbove - height, words.y + words.height + Tokens.welcomeActionsAbove)
        spacing: Tokens.welcomeCardGap

        Row {
            anchors.verticalCenter: parent.verticalCenter
            visible: keyPage.tried
            spacing: Tokens.iconGap
            Glyph {
                anchors.verticalCenter: parent.verticalCenter
                text: Tokens.glyphCheck
                tone: "accent"
            }
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                role: "strong"
                text: "Tried"
            }
        }
        Button {
            objectName: "welcome.try." + keyPage.key
            anchors.verticalCenter: parent.verticalCenter
            kind: keyPage.tried ? "plain" : "primary"
            filled: keyPage.tried
            text: keyPage.tried ? "Try again" : "Try it"
            onClicked: keyPage.welcome.tryKey(keyPage.key)
        }
        Txt {
            anchors.verticalCenter: parent.verticalCenter
            role: "sub"
            text: "or press"
        }
        KeyCombos {
            anchors.verticalCenter: parent.verticalCenter
            combos: [keyPage.about.caps]
        }
    }
}
