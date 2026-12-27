pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: colours

    required property AppsFacts facts
    required property AppsChanges changes
    required property var app
    required property bool followed
    readonly property var browser: appsTopic.data.browser ?? ({})
    readonly property bool followsTheme: !!browser.follow_theme
    readonly property bool sitesOn: !!browser.sites?.on
    readonly property var sites: browser.sites?.list ?? []
    readonly property list<string> others: facts.themedBrowsers().filter(other => other.id !== app.id).map(other => other.name)

    width: parent ? parent.width : implicitWidth
    visible: !!app.themed_browser

    Topic { id: appsTopic; name: colours.followed && colours.visible ? "apps" : "" }
    Header { text: "Colours" }
    SettingsGroup {
        SettingsRow {
            title: "Follow theme"
            sub: colours.others.length > 0 ? `Also changes ${Format.names(colours.others, colours.others.length)}` : ""
            trail: Component {
                Switch {
                    checked: colours.followsTheme
                    act: (on, done) => colours.changes.setBrowser({ follow_theme: on }, done)
                }
            }
        }
        SettingsRow {
            visible: colours.app.themed_browser === "zen-browser"
            title: "Translucent"
            sub: "Fully after Zen restarts"
            enabled: colours.followsTheme
            trail: Component {
                Switch {
                    checked: !!colours.browser.translucent
                    act: (on, done) => colours.changes.setBrowser({ translucent: on }, done)
                }
            }
        }
        SettingsRow {
            title: "Websites"
            sub: `Recolour ${Format.count(colours.sites.length, "supported site", "supported sites")} to match the theme`
            visible: colours.sites.length > 0
            enabled: colours.followsTheme
            trail: Component {
                Switch {
                    checked: colours.sitesOn
                    act: (on, done) => colours.changes.setBrowser({ sites: on }, done)
                }
            }
        }
        Repeater {
            model: colours.sites.length
            SettingsRow {
                id: siteRow
                required property int index
                readonly property var site: colours.sites[index] ?? ({ id: "", name: "", on: false })
                nested: true
                title: site.name
                enabled: colours.sitesOn
                trail: Component {
                    Switch {
                        checked: siteRow.site.on
                        act: (on, done) => colours.changes.setBrowser({ site: { id: siteRow.site.id, on: on } }, done)
                    }
                }
            }
        }
    }
}
