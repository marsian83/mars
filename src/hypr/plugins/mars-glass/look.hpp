// mars-glass: the options turned into the material's numbers, and hl.plugin.mars_glass.look() and status().
#pragma once

#include "common.hpp"

namespace mars_glass {

    struct SLook {
        float bend   = 0.F; // logical px the backdrop is pulled at the rim, where the lens bends most
        bool  rim    = false;
        float lo     = 0.F; // the backdrop's range is squeezed into lo..hi
        float hi     = 1.F;
        float sat    = 1.F;
        float edge   = 1.F; // how much of the bend and rim show, 0 to 1
        bool  active = false; // false: Hyprland's own blur, untouched

        bool  operator==(const SLook&) const = default;
    };

    // the red sample is pulled this much further than the green one, the blue as much less
    constexpr float CHROMA_SPREAD = 1.06F;

    void  registerOptions();
    SLook look(eSet set);
    bool  anyActive();
    // how far, in monitor px, the lens reads beyond a pixel it draws
    double reachPx(const SLook& l, double scale);
    // the same for whichever set reads further
    double reachPx(double scale);
    double largestScale();
    int    luaLook(lua_State* L);
    // drawing: the hooks are in (some glass is on and hooking worked), so the lens draws
    int    luaStatus(lua_State* L);

} // namespace mars_glass
