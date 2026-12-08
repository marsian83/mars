// mars-glass: the options turned into the material's numbers, and hl.plugin.mars_glass.look() and status().
#include "look.hpp"
#include "mars_hypr/status.hpp"
#include "hooks.hpp"
#include "lens.hpp"

namespace mars_glass {

    // the bend option is in slider units; this many logical px of pull per unit
    constexpr float BEND_PX_PER_UNIT = 0.8F;
    namespace {

        const SSetConfig& of(eSet set) {
            return set == eSet::PANELS ? cfg.panels : cfg.windows;
        }

        Config::INTEGER bendUnits(eSet set) {
            return std::clamp<Config::INTEGER>(of(set).bend->value(), 0, 100);
        }

        Config::INTEGER panelEdgeUnits() {
            return std::clamp<Config::INTEGER>(cfg.panelEdge->value(), 0, 100);
        }

        float edgeShare(eSet set) {
            return set == eSet::PANELS ? panelEdgeUnits() / 100.F : 1.F;
        }

        Config::INTEGER darkenUnits(eSet set) {
            return std::clamp<Config::INTEGER>(of(set).darken->value(), 0, 60);
        }

        SSetConfig makeSet(const char* bend, const char* rim, const char* darken) {
            using namespace Config::Values;
            return {
                .bend   = makeShared<CIntValue>(bend, "how far the backdrop bends in at the edges, 0 to 100", 0, SIntValueOptions{.min = 0, .max = 100}),
                .rim    = makeShared<CBoolValue>(rim, "light along the rounded edge", false),
                .darken = makeShared<CIntValue>(darken, "how far the backdrop's range is squeezed down, 0 to 60", 0, SIntValueOptions{.min = 0, .max = 60}),
            };
        }

        void pushSet(lua_State* L, eSet set, const char* bend, const char* rim, const char* darken) {
            lua_pushinteger(L, bendUnits(set));
            lua_setfield(L, -2, bend);
            lua_pushboolean(L, of(set).rim->value());
            lua_setfield(L, -2, rim);
            lua_pushinteger(L, darkenUnits(set));
            lua_setfield(L, -2, darken);
        }

    } // namespace

    void registerOptions() {
        cfg.windows = makeSet("plugin:mars_glass:bend", "plugin:mars_glass:rim", "plugin:mars_glass:darken");
        cfg.panels  = makeSet("plugin:mars_glass:panel_bend", "plugin:mars_glass:panel_rim", "plugin:mars_glass:panel_darken");
        cfg.panelEdge = makeShared<Config::Values::CIntValue>("plugin:mars_glass:panel_edge", "how much of the bend and rim show on panels, 0 to 100", 100,
                                                              Config::Values::SIntValueOptions{.min = 0, .max = 100});
        for (const auto* set : {&cfg.windows, &cfg.panels})
            for (const auto& v : std::initializer_list<SP<Config::Values::IValue>>{set->bend, set->rim, set->darken})
                HyprlandAPI::addConfigValueV2(PHANDLE, v);
        HyprlandAPI::addConfigValueV2(PHANDLE, cfg.panelEdge);
    }

    SLook look(eSet set) {
        const auto BEND   = bendUnits(set);
        const auto DARKEN = darkenUnits(set);
        const bool RIM    = of(set).rim->value();
        const auto D      = DARKEN / 100.F;
        return {
            .bend   = BEND * BEND_PX_PER_UNIT,
            .rim    = RIM,
            .lo     = D * 0.04F,
            .hi     = 1.F - D,
            .sat    = 1.F + D * 0.9F,
            .edge   = edgeShare(set),
            .active = BEND > 0 || RIM || DARKEN > 0,
        };
    }

    bool anyActive() {
        return look(eSet::WINDOWS).active || look(eSet::PANELS).active;
    }

    double reachPx(const SLook& l, double scale) {
        if (!l.active || l.bend <= 0)
            return 0;
        return std::ceil(l.bend * CHROMA_SPREAD * scale) + 2;
    }

    double reachPx(double scale) {
        return std::max(reachPx(look(eSet::WINDOWS), scale), reachPx(look(eSet::PANELS), scale));
    }

    double largestScale() {
        double scale = 1;
        for (const auto& m : State::monitorState()->monitors())
            if (m)
                scale = std::max(scale, sc<double>(m->m_scale));
        return scale;
    }

    int luaLook(lua_State* L) {
        lua_newtable(L);
        pushSet(L, eSet::WINDOWS, "bend", "rim", "darken");
        pushSet(L, eSet::PANELS, "panel_bend", "panel_rim", "panel_darken");
        lua_pushinteger(L, panelEdgeUnits());
        lua_setfield(L, -2, "panel_edge");
        lua_pushboolean(L, anyActive());
        lua_setfield(L, -2, "active");
        lua_pushboolean(L, hooksIn());
        lua_setfield(L, -2, "hooked");
        lua_pushboolean(L, shaderReady());
        lua_setfield(L, -2, "shader");
        return 1;
    }

    int luaStatus(lua_State* L) {
        return mars_hypr::status::pushed(L, {{"drawing", hooksIn()}});
    }

} // namespace mars_glass
