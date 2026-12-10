#include "places.hpp"

#include <unistd.h>

#include <cmath>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <sstream>
#include <system_error>

namespace mars_float::places {

    namespace {

        std::filesystem::path stateFile() {
            const std::filesystem::path RELATIVE = std::filesystem::path{"mars"} / "float-places";
            if (const char* stateHome = std::getenv("XDG_STATE_HOME"); stateHome && stateHome[0] == '/')
                return std::filesystem::path{stateHome} / RELATIVE;
            if (const char* home = std::getenv("HOME"); home && home[0] == '/')
                return std::filesystem::path{home} / ".local" / "state" / RELATIVE;
            return {};
        }

        Vector2D rounded(const Vector2D& v) {
            return {std::round(v.x), std::round(v.y)};
        }

        std::optional<SEntry> readLine(const std::string& line) {
            std::istringstream in{line};
            double             x = 0, y = 0, w = 0, h = 0;
            if (!(in >> x >> y >> w >> h) || w < 1 || h < 1)
                return std::nullopt;
            std::string appClass;
            std::getline(in >> std::ws, appClass);
            if (appClass.empty())
                return std::nullopt;
            return SEntry{.appClass = std::move(appClass), .place = {.offset = {x, y}, .size = {w, h}}};
        }

        void keepNewest(SEntry entry) {
            std::erase_if(g_entries, [&](const SEntry& e) { return e.appClass == entry.appClass; });
            g_entries.push_back(std::move(entry));
            if (g_entries.size() > LIMIT)
                g_entries.erase(g_entries.begin(), g_entries.begin() + sc<std::ptrdiff_t>(g_entries.size() - LIMIT));
        }

        void save() {
            const auto FILE = stateFile();
            if (FILE.empty())
                return;
            std::error_code error;
            std::filesystem::create_directories(FILE.parent_path(), error);
            auto partial = FILE;
            partial += std::format(".partial.{}", getpid());
            {
                std::ofstream out{partial, std::ios::trunc};
                for (const auto& e : g_entries)
                    out << std::lround(e.place.offset.x) << ' ' << std::lround(e.place.offset.y) << ' ' << std::lround(e.place.size.x) << ' ' << std::lround(e.place.size.y) << ' '
                        << e.appClass << '\n';
                out.close();
                if (out.fail()) {
                    std::filesystem::remove(partial, error);
                    return;
                }
            }
            std::filesystem::rename(partial, FILE, error);
        }

    }

    void load() {
        g_entries.clear();
        const auto FILE = stateFile();
        if (FILE.empty())
            return;
        std::ifstream in{FILE};
        std::string   line;
        while (std::getline(in, line))
            if (auto entry = readLine(line))
                keepNewest(std::move(*entry));
    }

    void drop() {
        g_entries.clear();
        g_entries.shrink_to_fit();
    }

    std::optional<SPlace> find(const std::string& appClass) {
        const auto IT = std::ranges::find_if(g_entries, [&](const SEntry& e) { return e.appClass == appClass; });
        if (IT == g_entries.end())
            return std::nullopt;
        return IT->place;
    }

    void remember(const std::string& appClass, const SPlace& place) {
        if (appClass.empty() || appClass.contains('\n'))
            return;
        const SPlace ROUNDED = {.offset = rounded(place.offset), .size = rounded(place.size)};
        if (ROUNDED.size.x < 1 || ROUNDED.size.y < 1)
            return;
        if (!g_entries.empty()) {
            const auto& NEWEST = g_entries.back();
            if (NEWEST.appClass == appClass && NEWEST.place.offset == ROUNDED.offset && NEWEST.place.size == ROUNDED.size)
                return;
        }
        keepNewest({.appClass = appClass, .place = ROUNDED});
        save();
    }

}
