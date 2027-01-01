// The mars_hyprskeleton Lua functions.
#include "lua.hpp"
#include "cards.hpp"
#include "focus.hpp"
#include "reserve.hpp"
#include "card_actions.hpp"
#include "mars_hypr/icon_rect.hpp"

namespace mars_hyprskeleton {

std::string stringArg(lua_State* L, int idx) {
    if (lua_gettop(L) < idx || lua_isnil(L, idx))
        return "";
    const char* s = lua_tolstring(L, idx, nullptr);
    return s ? s : "";
}

int fail(lua_State* L, const std::string& why) {
    lua_pushboolean(L, 0);
    lua_pushstring(L, why.c_str());
    return 2;
}

int ok(lua_State* L) {
    lua_pushboolean(L, 1);
    return 1;
}

int luaReserve(lua_State* L) {
    const auto TOKEN = stringArg(L, 1);
    if (TOKEN.empty())
        return fail(L, "token required");
    if (find(TOKEN))
        return fail(L, "token in use");
    double delayMs = 0;
    if (lua_gettop(L) >= 8 && !lua_isnil(L, 8)) {
        if (!lua_isnumber(L, 8))
            return fail(L, "show_after_ms must be a number");
        delayMs = lua_tonumber(L, 8);
        if (!std::isfinite(delayMs) || delayMs < 0)
            return fail(L, "show_after_ms must be 0 or more");
    }
    std::optional<CBox> from;
    if (const auto TEXT = stringArg(L, 9); !TEXT.empty()) {
        from = mars_hypr::iconRectOf(TEXT);
        if (!from)
            return fail(L, "from must be x,y,w,h");
    }
    const auto PLACE_TEXT = stringArg(L, 10);
    const auto LET_GO_AT  = mars_hypr::openPlaceOf(PLACE_TEXT);
    if (!PLACE_TEXT.empty() && !LET_GO_AT)
        return fail(L, "place must be KIND x,y,w,h WORKSPACE");
    if (LET_GO_AT)
        delayMs = 0;
    SLaunch launch{.workspace = LET_GO_AT ? LET_GO_AT->workspace : stringArg(L, 2),
                   .icon      = stringArg(L, 3),
                   .name      = stringArg(L, 4),
                   .appClass  = stringArg(L, 6),
                   .scope     = stringArg(L, 7),
                   .caption   = "",
                   .place     = PLACE_TEXT,
                   .mars      = lua_gettop(L) >= 5 && lua_toboolean(L, 5),
                   .from      = from};
    if (LET_GO_AT)
        lookAt(launch.workspace);
    const auto PLACE = placeFor(launch);
    if (!PLACE)
        return fail(L, PLACE.error());

    auto& r  = g_reservations.emplace_back();
    r.token  = TOKEN;
    r.launch = std::move(launch);
    if (delayMs <= 0) {
        show(TOKEN, *PLACE, false);
        return ok(L);
    }
    r.held             = true;
    r.focusedAtReserve = Desktop::focusState()->window();
    if (PLACE->plan.floating)
        r.floating = PLACE->plan;
    r.showTimer = makeShared<CEventLoopTimer>(std::chrono::duration_cast<Time::steady_dur>(std::chrono::duration<double, std::milli>(delayMs)),
                                              [TOKEN](SP<CEventLoopTimer>, void*) { appear(TOKEN); }, nullptr);
    g_pEventLoopManager->addTimer(r.showTimer);
    return ok(L);
}

int luaClaimNext(lua_State* L) {
    const auto TOKEN = stringArg(L, 1);
    const auto R     = find(TOKEN);
    if (!R)
        return fail(L, "no such reservation");
    if (lua_gettop(L) < 2 || !lua_tolstring(L, 2, nullptr))
        return fail(L, "class regex required");
    try {
        R->claim = std::regex(lua_tolstring(L, 2, nullptr));
    } catch (const std::regex_error& e) { return fail(L, std::string{"bad regex: "} + e.what()); }
    return ok(L);
}

int luaSetCaption(lua_State* L) {
    if (auto* r = find(stringArg(L, 1)); r && r->held) {
        r->launch.caption = stringArg(L, 2);
        return ok(L);
    }
    const auto CARD = cardFor(stringArg(L, 1));
    if (!CARD)
        return fail(L, "no such reservation");
    if (CARD->mars)
        return ok(L);
    CARD->caption = stringArg(L, 2);
    CARD->captionTex.reset();
    CARD->captionAt = Time::steadyNow();
    ensureStageListener();
    return ok(L);
}

int luaRelease(lua_State* L) {
    const auto TOKEN = stringArg(L, 1);
    if (!find(TOKEN))
        return fail(L, "no such reservation");
    drop(TOKEN, true);
    return ok(L);
}

int luaClose(lua_State* L) {
    const auto CARD = cardHoldingFocus();
    if (CARD)
        closeCard(CARD);
    lua_pushboolean(L, CARD != nullptr);
    return 1;
}

int luaMinimize(lua_State* L) {
    const auto CARD = cardHoldingFocus();
    lua_pushboolean(L, CARD && minimizeCard(CARD));
    return 1;
}

int luaBringBack(lua_State* L) {
    const auto CARD = cardFor(stringArg(L, 1));
    lua_pushboolean(L, bringBack(CARD));
    return 1;
}

int luaList(lua_State* L) {
    std::string out;
    for (const auto& r : g_reservations) {
        const auto WS = r.workspace();
        out += std::format("{} {} {} {}\n", r.token, WS ? WS->addressableName() : "-", boxText(r.target ? r.target->position() : r.box()),
                           r.held ? "held" : r.target ? "tiled" : "floating");
    }
    for (const auto& c : g_cards)
        out += std::format("card {} {}{}{}{}\n", c->token, boxText(c->box), c->claimed ? " handoff" : c->leaveAt ? " leaving" : "", c->fill ? " filled" : "",
                           c->minimized ? " minimized" : "");
    lua_pushstring(L, out.c_str());
    return 1;
}

}
