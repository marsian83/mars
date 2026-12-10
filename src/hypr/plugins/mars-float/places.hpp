// Where each app last sat on a floating workspace: a small file read when the plugin turns on and
// written only when a move or resize ends or a window closes.
#pragma once
#include "common.hpp"

namespace mars_float::places {

    struct SPlace {
        Vector2D offset;
        Vector2D size;
    };

    struct SEntry {
        std::string appClass;
        SPlace      place;
    };

    inline constexpr size_t LIMIT = 256;

    inline std::vector<SEntry> g_entries;

    void                  load();
    void                  drop();
    std::optional<SPlace> find(const std::string& appClass);
    void                  remember(const std::string& appClass, const SPlace& place);

}
