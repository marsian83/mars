#pragma once
// The mars_hyprskeleton Lua functions.
#include "common.hpp"

namespace mars_hyprskeleton {

int luaReserve(lua_State* L);
int luaClaimNext(lua_State* L);
int luaSetCaption(lua_State* L);
int luaRelease(lua_State* L);
int luaClose(lua_State* L);
int luaMinimize(lua_State* L);
int luaBringBack(lua_State* L);
int luaList(lua_State* L);

}
