// mars-copilot's rig test (rig/run): two keyboards of its own, mars-copilot-test (1, made at load) and
// mars-copilot-test-2 (2), that send the keys Lua gives them, and a log of the keys Hyprland went on with. The log listens to input.keyboard.key, which
// fires inside CInputManager::onKeyboardKey, so it sees only what mars-copilot let through or delivered.
#include <hyprland/src/includes.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/devices/IKeyboard.hpp>
#include <hyprland/src/event/EventBus.hpp>
#include <hyprland/src/managers/input/InputManager.hpp>
#include <aquamarine/input/Input.hpp>
#include <lua.hpp>

#include <algorithm>
#include <array>
#include <cstdlib>
#include <stdexcept>
#include <utility>
#include <fstream>
#include <string>

namespace mars_copilot_rig {

    constexpr const char* PLUGIN = "mars-copilot-rig";
    constexpr const char* LUA_NS = "mars_copilot_rig";
    constexpr std::array<const char*, 2> NAMES = {"mars-copilot-test", "mars-copilot-test-2"};

    class CFakeKeyboard : public Aquamarine::IKeyboard {
      public:
        explicit CFakeKeyboard(std::string name) : m_name(std::move(name)) {}

        const std::string& getName() override {
            return m_name;
        }

      private:
        std::string m_name;
    };

    inline HANDLE                                   PHANDLE = nullptr;
    inline std::array<SP<Aquamarine::IKeyboard>, 2> g_keyboards;
    inline CHyprSignalListener                      g_keyListener;
    inline std::string                              g_seen;

    size_t which(lua_State* L, int arg) {
        const auto WHICH = luaL_optinteger(L, arg, 1);
        luaL_argcheck(L, WHICH == 1 || WHICH == 2, arg, "keyboard 1 or 2");
        return size_t(WHICH - 1);
    }

    void make(size_t i) {
        if (g_keyboards[i])
            return;
        g_keyboards[i] = makeShared<CFakeKeyboard>(NAMES[i]);
        g_pInputManager->newKeyboard(g_keyboards[i]);
    }

    // the keyboard goes the way a real one does: Hyprland drops its CKeyboard on the destroy event
    void drop(size_t i) {
        if (!g_keyboards[i])
            return;
        g_keyboards[i]->events.destroy.emit();
        g_keyboards[i].reset();
    }

    // key(code, pressed, ms, which = 1): one key event from a keyboard, as libinput would send it
    int luaKey(lua_State* L) {
        const auto CODE    = luaL_checkinteger(L, 1);
        const bool PRESSED = lua_toboolean(L, 2);
        const auto MS      = luaL_checkinteger(L, 3);
        const auto I       = which(L, 4);
        if (!g_keyboards[I])
            return luaL_error(L, "keyboard %d is not there", int(I + 1));
        g_keyboards[I]->events.key.emit(Aquamarine::IKeyboard::SKeyEvent{.timeMs = uint32_t(MS), .key = uint32_t(CODE), .pressed = PRESSED});
        return 0;
    }

    // make(which) and drop(which): plug a keyboard in, or pull it out
    int luaMake(lua_State* L) {
        make(which(L, 1));
        return 0;
    }

    int luaDrop(lua_State* L) {
        drop(which(L, 1));
        return 0;
    }

    // seat(): the keys the seat has down (CInputManager::m_pressed) by code, as "seat=a,b " in the log
    int luaSeat(lua_State*) {
        std::string keys;
        auto        down = g_pInputManager->getKeysFromAllKBs();
        std::ranges::sort(down);
        for (const auto CODE : down)
            keys += (keys.empty() ? "" : ",") + std::to_string(CODE);
        g_seen += "seat=" + keys + " ";
        return 0;
    }

    // note(text): a word in the log, between keys
    int luaNote(lua_State* L) {
        g_seen += std::string{luaL_checkstring(L, 1)} + " ";
        return 0;
    }

    // clear(): forgets the log, for a check of what is down only
    int luaClear(lua_State*) {
        g_seen.clear();
        return 0;
    }

    // seen(which = 1): the log since the last call and that keyboard's modifiers as Hyprland reads them,
    // written to $XDG_RUNTIME_DIR/mars-copilot-rig.seen (hyprctl eval answers only "ok")
    int luaSeen(lua_State* L) {
        const auto I    = which(L, 1);
        uint32_t   mods = 0;
        for (const auto& kb : g_pInputManager->m_keyboards)
            if (kb->m_hlName == NAMES[I])
                mods = uint32_t(kb->getModifiers());
        const char* runtime = std::getenv("XDG_RUNTIME_DIR");
        std::ofstream{std::string{runtime ? runtime : "/tmp"} + "/mars-copilot-rig.seen", std::ios::trunc} << g_seen << "mods=" << mods << "\n";
        g_seen.clear();
        return 0;
    }

}

using namespace mars_copilot_rig;

APICALL EXPORT std::string PLUGIN_API_VERSION() {
    return HYPRLAND_API_VERSION;
}

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE handle) {
    PHANDLE = handle;

    g_keyListener = Event::bus()->m_events.input.keyboard.key.listen([](IKeyboard::SKeyEvent e, Event::SCallbackInfo&) {
        g_seen += std::to_string(e.keycode) + (e.state == WL_KEYBOARD_KEY_STATE_PRESSED ? "+ " : "- ");
    });
    make(0);

    for (const auto& [name, fn] : {std::pair{"key", luaKey}, std::pair{"make", luaMake}, std::pair{"drop", luaDrop}, std::pair{"seat", luaSeat},
                                   std::pair{"note", luaNote}, std::pair{"clear", luaClear}, std::pair{"seen", luaSeen}})
        if (!HyprlandAPI::addLuaFunction(PHANDLE, LUA_NS, name, fn))
            throw std::runtime_error(std::string{"["} + PLUGIN + "] registering hl.plugin." + LUA_NS + "." + name + " failed");

    return {PLUGIN, "a scripted keyboard for mars-copilot's rig test", "marsian", "0.1"};
}

// the keyboards go while their vtables are still mapped
APICALL EXPORT void PLUGIN_EXIT() {
    g_keyListener.reset();
    drop(1);
    drop(0);
}
