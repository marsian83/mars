pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: added

    required property AppsChanges changes
    required property var app
    required property bool followed
    required property Menu menu
    readonly property bool inZen: app.themed_browser === "zen-browser"
    readonly property var features: appsTopic.data.browser?.features?.list ?? []
    readonly property var words: ({
        picture_in_picture: { title: "Picture-in-picture", sub: "Players take the video's shape and stay out of its way" },
        automatic_picture_in_picture: { title: "Automatic picture-in-picture", sub: "A playing video follows you to other tabs and apps" },
        send_to_device: { title: "Send to device", sub: "Right-click to send links, images and text to your phone" },
        pull_to_reload: { title: "Pull to reload", sub: "Pull down at the top of a page" },
        finished_downloads: { title: "Download notifications", sub: "Open a file or show it in Files once it's downloaded" },
        floating_pop_ups: { title: "Floating pop-ups", sub: "Sign-in and password manager windows open at their own size, in the middle" },
        sign_in_codes: { title: "Sign-in codes", sub: "Codes from your mail and messages, offered where a site asks for one" },
        copy_image_text: { title: "Copy text from images", sub: "Right-click an image to copy the words in it" },
        web_apps: { title: "Websites as apps", sub: "Right-click a tab or page to install its site as an app" },
        whole_page: { title: "Full-page screenshots", sub: "A screenshot of a long page offers the rest of it" }
    })

    readonly property bool hasPlayers: features.find(feature => feature.id === "picture_in_picture")?.on ?? true

    readonly property HeldPick topButton: HeldPick { inEffect: appsTopic.data.browser?.features?.scroll_to_top ?? "bottom_right" }

    width: parent ? parent.width : implicitWidth
    visible: inZen && !!appsTopic.data.browser?.features?.able

    Topic { id: appsTopic; name: added.followed && added.inZen ? "apps" : "" }
    Header { text: "In Zen" }
    SettingsGroup {
        SettingsRow {
            objectName: "apps.scroll_to_top"
            title: "Scroll to top"
            sub: "A button on long pages, once you scroll back up"
            pickMenu: added.menu
            pickOptions: [["Bottom right", "bottom_right"], ["Bottom centre", "bottom_center"], ["Top centre", "top_center"], ["None", "none"]]
            pickChosen: added.topButton.shown
            onPickMade: place => added.topButton.choose(place, (asked, done) => added.changes.setScrollToTop(asked, done))
        }
        Repeater {
            model: added.features.length
            SettingsRow {
                id: featureRow
                required property int index
                readonly property var feature: added.features[index] ?? ({ id: "", on: false })
                readonly property var words: added.words[feature.id] ?? ({ title: "", sub: "" })
                enabled: feature.id !== "automatic_picture_in_picture" || added.hasPlayers
                title: words.title
                sub: words.sub
                trail: Component {
                    Switch {
                        checked: featureRow.feature.on && featureRow.enabled
                        act: (on, done) => added.changes.setBrowser({ feature: { id: featureRow.feature.id, on: on } }, done)
                    }
                }
            }
        }
    }
}
