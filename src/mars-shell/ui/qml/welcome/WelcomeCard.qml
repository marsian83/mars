pragma ComponentBehavior: Bound
import QtQuick

Glass {
    id: card
    objectName: "welcome.card"

    required property Welcome welcome
    readonly property alias pages: pageStack
    readonly property alias apps: appsPage
    readonly property real pageHeight: height - 2 * hairline - footer.height
    readonly property string step: pages.current
    readonly property real closeInset: Tokens.welcomeInset - (Tokens.iconButton - Tokens.secondary) / 2

    width: Tokens.welcomeWidth
    height: Tokens.welcomeHeight
    corner: Tokens.window
    defaultCorner: Tokens.defaultWindow

    backdrop: [
        Planet {
            anchors.fill: parent
            folder: card.welcome.folder
            live: card.step === "hello" && card.welcome.isOpen && !card.welcome.away
        }
    ]

    Pages {
        id: pageStack
        width: parent.width
        height: card.pageHeight

        Page {
            name: "hello"
            WelcomeHello {
                width: parent.width
                height: card.pageHeight
                fact: card.welcome.fact
            }
        }
        Page {
            name: "launcher"
            WelcomeKey {
                width: parent.width
                height: card.pageHeight
                welcome: card.welcome
                key: "launcher"
            }
        }
        Page {
            name: "overview"
            WelcomeKey {
                width: parent.width
                height: card.pageHeight
                welcome: card.welcome
                key: "overview"
            }
        }
        Page {
            name: "lens"
            WelcomeKey {
                width: parent.width
                height: card.pageHeight
                welcome: card.welcome
                key: "lens"
            }
        }
        Page {
            name: "shortcuts"
            WelcomeKey {
                width: parent.width
                height: card.pageHeight
                welcome: card.welcome
                key: "shortcuts"
            }
        }
        Page {
            name: "setup"
            WelcomeSetup {
                width: parent.width
                height: card.pageHeight
                welcome: card.welcome
                watching: card.step === "setup" && card.welcome.isOpen
            }
        }
        Page {
            name: "apps"
            WelcomeApps {
                id: appsPage
                width: parent.width
                height: card.pageHeight
                welcome: card.welcome
                here: card.step === "apps" && card.welcome.isOpen
            }
        }
        Page {
            name: "finish"
            WelcomeSetup {
                width: parent.width
                height: card.pageHeight
                welcome: card.welcome
                finishing: true
                watching: card.step === "finish" && card.welcome.isOpen
            }
        }
    }

    StepFooter {
        id: footer
        y: card.height - 2 * card.hairline - height
        inset: Tokens.welcomeInset
        count: card.welcome.steps.length
        current: card.welcome.index
        dotted: card.welcome.firstLogin
        lined: card.step !== "hello"
        nextText: !card.welcome.firstLogin ? (card.welcome.rowsLeft > 0 ? "Later" : "Done")
                : card.welcome.index === count - 1 ? "Done"
                : card.step === "hello" ? "Get started"
                : "Continue"
        nextPrimary: !card.welcome.firstLogin ? card.welcome.rowsLeft === 0
                   : !card.welcome.tryFirst
        onSteppedBack: card.welcome.go(card.welcome.index - 1)
        onContinued: card.welcome.forward()
        onPicked: index => card.welcome.go(index)
    }

    GlyphButton {
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: card.closeInset
        glyph: Tokens.glyphClose
        glyphSize: Tokens.secondary
        filled: true
        tip: "Close"
        onClicked: card.welcome.close()
    }
}
