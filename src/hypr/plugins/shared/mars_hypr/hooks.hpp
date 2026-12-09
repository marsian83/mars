// mars_hypr: finding a Hyprland function by the start of its demangled name and hooking it, failing with the plugin's name.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/plugins/HookSystem.hpp>

#include <cxxabi.h>

#include <cstdlib>
#include <initializer_list>
#include <iterator>
#include <memory>
#include <stdexcept>
#include <string>

#pragma GCC visibility push(hidden)

namespace mars_hypr {

    inline std::string demangle(const std::string& mangled) {
        int                                       status = 0;
        std::unique_ptr<char, decltype(&std::free)> name{abi::__cxa_demangle(mangled.c_str(), nullptr, nullptr, &status), &std::free};
        return status == 0 && name ? std::string{name.get()} : mangled;
    }

    inline void* findExact(HANDLE handle, const char* plugin, const std::string& name, const std::string& wanted) {
        void* found = nullptr;
        for (const auto& f : HyprlandAPI::findFunctionsByName(handle, name)) {
            if (!demangle(f.signature).starts_with(wanted))
                continue;
            if (found)
                throw std::runtime_error(std::string{"["} + plugin + "] " + wanted + " is ambiguous");
            found = f.address;
        }
        if (!found)
            throw std::runtime_error(std::string{"["} + plugin + "] " + wanted + " not found");
        return found;
    }

    inline CFunctionHook* createHook(HANDLE handle, const char* plugin, const std::string& name, const std::string& wanted, void* to) {
        auto* hook = HyprlandAPI::createFunctionHook(handle, findExact(handle, plugin, name, wanted), to);
        if (!hook)
            throw std::runtime_error(std::string{"["} + plugin + "] could not hook " + wanted);
        return hook;
    }

    inline CFunctionHook* hookOrThrow(HANDLE handle, const char* plugin, const std::string& name, const std::string& wanted, void* to) {
        auto* hook = createHook(handle, plugin, name, wanted, to);
        if (!hook->hook()) {
            HyprlandAPI::removeFunctionHook(handle, hook);
            throw std::runtime_error(std::string{"["} + plugin + "] hooking " + wanted + " failed");
        }
        return hook;
    }

    // A set a plugin hooks in and out while it runs: all of them in order, or, when one fails, none
    // (those before it are unhooked again, and all stay created to try again later).
    inline bool hookSet(std::initializer_list<CFunctionHook*> hooks) {
        for (auto it = hooks.begin(); it != hooks.end(); ++it) {
            if ((*it)->hook())
                continue;
            while (it != hooks.begin())
                (*--it)->unhook();
            return false;
        }
        return true;
    }

    // a set hooked once for the plugin's life: on failure every one of them is removed
    inline bool hookAll(HANDLE handle, std::initializer_list<CFunctionHook*> hooks) {
        if (hookSet(hooks))
            return true;
        for (auto* hook : hooks)
            HyprlandAPI::removeFunctionHook(handle, hook);
        return false;
    }

    // unhooks a set, last first
    inline void unhookSet(std::initializer_list<CFunctionHook*> hooks) {
        for (auto it = std::rbegin(hooks); it != std::rend(hooks); ++it)
            (*it)->unhook();
    }

}

#pragma GCC visibility pop
