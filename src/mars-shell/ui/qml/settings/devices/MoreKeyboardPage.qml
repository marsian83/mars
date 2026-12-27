pragma ComponentBehavior: Bound
import QtQuick

SettingsSubpage {
    id: more

    required property KeyboardPage page
    readonly property var input: page.input
    readonly property var copilot: input.copilot_key ?? null
    readonly property var dictation: dictationTopic.data
    readonly property bool dictationSupported: dictation.state !== "unsupported"
    readonly property var copilotChoices: [["Dictation", "dictation"], ["Right Ctrl", "right_ctrl"], ["Super", "super"], ["Super + Shift", "super_shift"]]
    readonly property var accentChoices: [["Off", "off"], ["Right Alt", "right_alt"], ["Right Ctrl", "right_ctrl"]]
    readonly property string accentKey: input.accent_key ?? ""
    readonly property string accentKeyName: accentChoices.find(option => option[1] === accentKey)?.[0] ?? ""

    name: "more"
    title: "More keyboard settings"

    function copilotOptions(): var {
        return copilotChoices.filter(option => option[1] !== "dictation" || dictationSupported || copilot.wanted === "dictation")
    }
    function copilotNote(): string {
        const wanted = copilotChoices.find(option => option[1] === copilot.wanted)?.[0] ?? ""
        const meanwhile = dictationSupported ? "Until then the key dictates." : "Until then the key does nothing."
        if (copilot.choice !== copilot.wanted)
            return copilot.installed ? `The key couldn't be set up as ${wanted}. ${meanwhile}`
                                     : `${wanted} needs the mars-copilot plugin, which isn't loaded in Hyprland. ${meanwhile}`
        if (copilot.wanted === "dictation" && !dictationSupported)
            return dictation.message ?? ""
        if (!copilot.holds && copilot.wanted !== "dictation")
            return "This key can't be held: tap it, then press the other key."
        if (copilot.wanted === "super" || copilot.wanted === "right_ctrl")
            return "For shortcuts with Shift, press Shift first or use Right Shift."
        return ""
    }

    Topic { id: dictationTopic; name: more.copilot ? "dictate.setup" : "" }

    SettingsGroup {
        SettingsRow {
            visible: more.copilot !== null
            title: "Copilot key acts as"
            sub: more.copilot ? more.copilotNote() : ""
            pickMenu: more.page.pageMenu
            pickOptions: more.copilot ? more.copilotOptions() : []
            pickChosen: more.copilot ? more.copilot.wanted : ""
            onPickMade: key => more.page.set({ copilot_key: key }, null)
        }
        SettingsRow {
            title: "Accent key"
            sub: more.accentKey === "right_alt" || more.accentKey === "right_ctrl" ? `Press ${more.accentKeyName}, then ’ and e, for é` : "A key for typing letters like é and ñ"
            pickMenu: more.page.pageMenu
            pickOptions: more.accentChoices.filter(option => (more.input.accent_keys ?? []).includes(option[1]))
            pickChosen: more.accentKey
            onPickMade: key => more.page.set({ accent_key: key }, null)
        }
        SettingsRow {
            visible: !!more.input.number_pad
            title: "Num Lock on at login"
            sub: "The number pad types numbers right away"
            trail: Component {
                Switch {
                    checked: !!more.input.num_lock
                    act: (on, done) => more.page.set({ num_lock: on }, done)
                }
            }
        }
    }
    Repeater {
        model: more.input.keyboards ?? []
        Column {
            id: keyboard
            required property var modelData
            width: parent.width
            Header { text: keyboard.modelData.built_in ? "Built-in keyboard" : keyboard.modelData.name }
            SettingsGroup {
                SettingsRow {
                    title: "Swap Alt and Super"
                    sub: "Mac keyboards have these two the other way round"
                    trail: Component {
                        Switch {
                            checked: keyboard.modelData.swapped
                            act: (on, done) => more.page.set({ swap_alt_super: { keyboard: keyboard.modelData.key, on: on } }, done)
                        }
                    }
                }
            }
        }
    }
}
