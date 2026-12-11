pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var browser: appsTopic.data.browser ?? ({})
    readonly property bool hasBrowser: !!browser.installed
    readonly property bool followsTheme: !!browser.follow_theme
    readonly property bool translucent: !!browser.translucent
    readonly property bool sitesOn: !!browser.sites?.on
    readonly property var sites: browser.sites?.list ?? []
    readonly property var roleNames: ({ browser: "Web browser", mail: "Mail", files: "Files", terminal: "Terminal",
        text: "Text editor", images: "Images", video: "Video", music: "Music", pdf: "PDF" })
    readonly property var roleKinds: ({ browser: "web pages", text: "text files", images: "images", video: "videos",
        music: "audio files" })
    readonly property var iconColors: [{ key: "original", name: "Original" }, { key: "tinted", name: "Tinted" }]
    readonly property HeldPick iconColor: HeldPick { inEffect: appsTopic.data.icon_color ?? "original" }
    readonly property var namedRoles: (defaultsTopic.data.roles ?? []).filter(known => roleNames[known.role] !== undefined)

    function setBrowser(change: var, then: var): void {
        run("apps.browser", change, then)
    }
    function setRole(role: string, app: string, done: var): void {
        runFor(`default.${role}`, "handlers.set_role", { role: role, app: app }, done)
    }

    Topic { id: appsTopic; name: "apps" }
    Topic { id: defaultsTopic; name: "handlers.defaults" }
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
    Header { text: "Default apps"; first: !appsTopic.ready; visible: page.namedRoles.length > 0 }
    SettingsGroup {
        visible: page.namedRoles.length > 0
        Repeater {
            model: page.namedRoles.length
            DefaultAppRow {
                id: roleRow
                required property int index
                role: page.namedRoles[index] ?? ({ role: "" })
                title: page.roleNames[role.role] ?? ""
                kind: page.roleKinds[role.role] ?? "files"
                pickMenu: menu
                act: (app, done) => page.setRole(roleRow.role.role, app, done)
            }
        }
    }
    OpenAtLoginGroup { host: page }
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
}
