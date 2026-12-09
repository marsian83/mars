pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: setupPage

    required property Welcome welcome
    required property bool watching
    property bool finishing: false
    readonly property int rowsLeft: welcome.rowsLeft

    Column {
        x: Tokens.welcomeInset
        y: Tokens.welcomeTitleAbove
        width: setupPage.width - 2 * Tokens.welcomeInset
        spacing: Tokens.welcomeListAbove

        Column {
            width: parent.width
            spacing: Tokens.welcomeLineAbove
            Txt {
                role: "display"
                text: !setupPage.finishing ? "Make it yours" : setupPage.rowsLeft > 0 ? "Finish setting up" : "All set"
            }
            Txt {
                width: Tokens.welcomeLineWidth
                role: "body"
                wrapMode: Text.Wrap
                text: !setupPage.finishing ? "A few things worth a minute now. Anything you skip waits in Settings."
                    : setupPage.rowsLeft > 0 ? `${Format.count(setupPage.rowsLeft, "thing", "things")} left. Hide any you don't need.`
                    : "Everything's done. This won't come back."
            }
        }
        Group {
            width: parent.width
            SecureBootRow {
                welcome: setupPage.welcome
                watching: setupPage.watching
                menu: rowMenu
            }
            GitHubRow {
                welcome: setupPage.welcome
                watching: setupPage.watching
            }
            DictationRow {
                welcome: setupPage.welcome
                watching: setupPage.watching
            }
            PhoneRow {
                welcome: setupPage.welcome
            }
            FingerprintRow {
                welcome: setupPage.welcome
                watching: setupPage.watching
            }
        }
        WelcomeFact {
            width: parent.width
            visible: setupPage.finishing
            text: setupPage.welcome.fact
        }
    }

    Menu { id: rowMenu }
}
