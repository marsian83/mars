pragma ComponentBehavior: Bound
import QtQuick

SettingsSubpage {
    id: subpage

    required property AppsFacts facts
    required property AppsChanges changes
    required property AppRemoval removal
    required property SolidWindows solid
    required property bool followed
    required property Menu menu
    required property string appId
    property var app: facts.nobody
    readonly property var found: facts.appWith(appId)

    name: "app"
    title: app.name
    onFoundChanged: if (found !== null) app = found
    onAppIdChanged: scroller.toTop()

    Loader {
        width: parent.width
        active: subpage.visible && subpage.app.id !== ""
        sourceComponent: Column {
            SettingsHero {
                name: subpage.app.name
                words: subpage.facts.aboutWords(subpage.app)
                AppIcon {
                    readonly property int pictureSize: 72
                    size: pictureSize
                    names: [subpage.app.icon ?? ""]
                }
                trail: [
                    ProgressButton {
                        id: removeButton
                        objectName: "apps.remove"
                        visible: subpage.app.removable
                        squared: true
                        label: "Remove…"
                        busy: subpage.removal.working
                        blocked: subpage.removal.blocked
                        progress: subpage.removal.progress
                        cancellable: subpage.removal.cancellable
                        onClicked: subpage.removal.ask(removeButton)
                        onCancelled: subpage.removal.cancel()
                    },
                    Button {
                        id: removeWebAppButton
                        objectName: "apps.remove_web_app"
                        visible: subpage.app.from === "web"
                        text: "Remove…"
                        onClicked: subpage.menu.confirm(removeWebAppButton, "Remove", `Remove ${subpage.app.name}? You stay signed in to the site in Zen.`, () => subpage.changes.removeWebApp(subpage.app))
                    },
                    Button {
                        objectName: "apps.open"
                        text: "Open"
                        filled: true
                        onClicked: subpage.changes.open(subpage.app)
                    }
                ]
            }
            AppDefaults {
                id: defaults
                facts: subpage.facts
                changes: subpage.changes
                app: subpage.app
            }
            BrowserFeatures {
                changes: subpage.changes
                menu: subpage.menu
                app: subpage.app
                followed: subpage.followed
            }
            BrowserColours {
                id: colours
                facts: subpage.facts
                changes: subpage.changes
                app: subpage.app
                followed: subpage.followed
            }
            AppChoices {
                facts: subpage.facts
                changes: subpage.changes
                solid: subpage.solid
                app: subpage.app
                alone: !defaults.visible && !colours.visible
                followed: subpage.followed
            }
        }
    }
}
