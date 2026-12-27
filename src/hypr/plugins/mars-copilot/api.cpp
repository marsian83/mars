// mars-copilot: hl.plugin.mars_copilot.set{device, press, holds, burst_ms, act} (copilot-key.lua) and status().
#include "api.hpp"
#include "keys.hpp"
#include "mars_hypr/status.hpp"

#include <optional>
#include <string>

namespace mars_copilot {

    namespace {

        constexpr size_t      MAX_KEYS = 8;
        constexpr lua_Integer MAX_CODE = 767; // KEY_MAX

        int fail(lua_State* L, const std::string& why) {
            lua_pushboolean(L, 0);
            lua_pushstring(L, why.c_str());
            return 2;
        }

        int ok(lua_State* L) {
            lua_pushboolean(L, 1);
            return 1;
        }

        std::optional<std::string> stringField(lua_State* L, const char* name) {
            lua_getfield(L, 1, name);
            std::optional<std::string> out;
            if (lua_type(L, -1) == LUA_TSTRING)
                out = lua_tostring(L, -1);
            lua_pop(L, 1);
            return out;
        }

        std::optional<std::vector<uint32_t>> pressField(lua_State* L) {
            lua_getfield(L, 1, "press");
            std::optional<std::vector<uint32_t>> out;
            if (lua_istable(L, -1)) {
                const auto COUNT = lua_rawlen(L, -1);
                out.emplace();
                for (lua_Unsigned i = 1; out && i <= COUNT; ++i) {
                    lua_rawgeti(L, -1, lua_Integer(i));
                    int        isInteger = 0;
                    const auto CODE      = lua_tointegerx(L, -1, &isInteger);
                    lua_pop(L, 1);
                    if (!isInteger || CODE < 1 || CODE > MAX_CODE || out->size() == MAX_KEYS)
                        out.reset();
                    else
                        out->push_back(uint32_t(CODE));
                }
                if (out && out->empty())
                    out.reset();
            }
            lua_pop(L, 1);
            return out;
        }

    } // namespace

    // act "none" (or none given) stops rewriting; the rest of the table matters only for the others
    int luaSet(lua_State* L) {
        if (g_broken)
            return fail(L, "mars-copilot turned off after an error; load it again");
        if (!lua_istable(L, 1))
            return fail(L, "set takes a table");

        const auto ACT = stringField(L, "act").value_or("none");
        if (ACT == "none") {
            rewrite("", std::nullopt);
            return ok(L);
        }

        SSetup setup;
        if (ACT == "right_ctrl")
            setup.target = eTarget::RIGHT_CTRL;
        else if (ACT == "super")
            setup.target = eTarget::SUPER;
        else if (ACT == "super_shift")
            setup.target = eTarget::SUPER_SHIFT;
        else
            return fail(L, "act is right_ctrl, super, super_shift or none");

        const auto DEVICE = stringField(L, "device");
        if (!DEVICE || DEVICE->empty())
            return fail(L, "device is the keyboard's name, as hyprctl devices shows it");

        auto press = pressField(L);
        if (!press)
            return fail(L, "press is a list of 1 to 8 key codes");
        setup.press = std::move(*press);

        lua_getfield(L, 1, "holds");
        const bool HOLDS_GIVEN = lua_isboolean(L, -1);
        setup.holds            = lua_toboolean(L, -1);
        lua_pop(L, 1);
        if (!HOLDS_GIVEN)
            return fail(L, "holds is true or false");

        lua_getfield(L, 1, "burst_ms");
        int        isInteger = 0;
        const bool NO_BURST  = lua_isnil(L, -1);
        const auto BURST     = lua_tointegerx(L, -1, &isInteger);
        lua_pop(L, 1);
        if (!NO_BURST && (!isInteger || BURST < 0 || BURST > lua_Integer(MAX_BURST_MS)))
            return fail(L, "burst_ms is 0 to " + std::to_string(MAX_BURST_MS));
        setup.burstMs = NO_BURST ? 0 : uint32_t(BURST);

        if (!rewrite(*DEVICE, std::move(setup)))
            return fail(L, "hooking Hyprland's key path failed");
        return ok(L);
    }

    int luaStatus(lua_State* L) {
        return mars_hypr::status::pushed(L, {{"rewriting", rewriting()}});
    }

}
