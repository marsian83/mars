pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property bool seen: OnScreen.shown
    readonly property var browser: appsTopic.data.browser ?? ({})
    readonly property bool hasBrowser: !!browser.installed
    readonly property bool followsTheme: !!browser.follow_theme
    readonly property bool translucent: !!browser.translucent
    readonly property bool sitesOn: !!browser.sites?.on
    readonly property var sites: browser.sites?.list ?? []
    readonly property var iconColors: [{ key: "original", name: "Original" }, { key: "tinted", name: "Tinted" }]
    readonly property HeldPick iconColor: HeldPick { inEffect: appsTopic.data.icon_color ?? "original" }

    function setBrowser(change: var, then: var): void {
        run("apps.browser", change, then)
    }

    onVisibleChanged: if (!visible) list.showAll()
    onWantedRowChanged: if (wantedRow !== "") list.showAll()

    AppsFacts { id: facts; followed: page.seen }
    Topic { id: appsTopic; name: "apps" }
    AppsChanges { id: changes; host: page }
    RowAccordion { id: accordion; box: page.scroller }
    aside: Menu { id: menu }

    SettingsGroup {
        visible: appsTopic.ready
        SettingsRow {
            title: "Theme apps"
            sub: "Use the theme's colours in other apps"
            trail: Component {
                Switch {
                    checked: !!appsTopic.data.theme_apps
                    act: (on, done) => page.run("apps.theme_apps", { on: on }, done)
                }
            }
        }
        SettingsRow {
            title: "Icon color"
            sub: "Tinted app icons match the theme, downloaded from GitHub"
            trail: Component {
                Segmented {
                    objectName: "settings.apps.icon_color"
                    choices: page.iconColors
                    chosen: page.iconColor.shown
                    onPicked: key => page.iconColor.choose(key, (color, done) => page.run("apps.icon_color", { color: color }, done))
                }
            }
        }
    }
    Gap { visible: appsTopic.ready }
    SettingsGroup {
        SettingsRow {
            objectName: "apps.defaults"
            title: "Default apps"
            sub: "What opens web pages, files and folders"
            chevron: true
            clickable: true
            onClicked: page.enter(defaultsPage.name)
        }
        SettingsRow {
            objectName: "apps.at_login"
            title: "Open at login"
            value: !facts.loginKnown ? "" : facts.startCount === 0 ? "None" : Format.count(facts.startCount, "app", "apps")
            chevron: true
            clickable: true
            onClicked: page.enter(loginPage.name)
        }
    }
    Header { text: "Browsers"; visible: page.hasBrowser }
    SettingsGroup {
        visible: page.hasBrowser
        SettingsRow {
            title: "Follow theme"
            trail: Component {
                Switch {
                    checked: page.followsTheme
                    act: (on, done) => page.setBrowser({ follow_theme: on }, done)
                }
            }
        }
        SettingsRow {
            title: "Translucent"
            sub: "Zen, fully after it restarts"
            enabled: page.followsTheme
            trail: Component {
                Switch {
                    checked: page.translucent
                    act: (on, done) => page.setBrowser({ translucent: on }, done)
                }
            }
        }
        SettingsRow {
            title: "Websites"
            sub: "Recolour supported sites to match the theme"
            visible: page.sites.length > 0
            enabled: page.followsTheme
            trail: Component {
                Switch {
                    checked: page.sitesOn
                    act: (on, done) => page.setBrowser({ sites: on }, done)
                }
            }
        }
        Repeater {
            model: page.sites.length
            SettingsRow {
                id: siteRow
                required property int index
                readonly property var site: page.sites[index] ?? ({ id: "", name: "", on: false })
                nested: true
                title: site.name
                enabled: page.sitesOn
                trail: Component {
                    Switch {
                        checked: siteRow.site.on
                        act: (on, done) => page.setBrowser({ site: { id: siteRow.site.id, on: on } }, done)
                    }
                }
            }
        }
    }
    Gap {}
    AppList {
        id: list
        facts: facts
        box: page.scroller
    }
    Gap { visible: others.visible }
    SettingsGroup {
        id: others
        visible: !list.searching && facts.cameWithOthers.length > 0
        CameWithOthers {
            apps: facts.cameWithOthers
            accordion: accordion
        }
    }

    subpages: [
        DefaultAppsPage {
            id: defaultsPage
            facts: facts
            changes: changes
            menu: menu
        },
        LoginPage {
            id: loginPage
            facts: facts
            changes: changes
        }
    ]
}
