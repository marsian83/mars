-- Runs once, at login (hyprlang's exec-once). Only what needs Hyprland's own process or runs
-- once per login stays here. Every daemon is a systemd user unit instead
-- (mars/.config/systemd/user, in its feature's slice, restarted on a crash; the catalog is
-- share/mars/features.toml): a new daemon is a unit, not a line here.
-- settings.toml's [features] off lists the machine's switched-off features.
local function feature_off(id)
    local file = io.open((os.getenv("HOME") or "") .. "/.config/mars/settings.toml")
    if not file then return false end
    local text = file:read("a")
    file:close()
    local section = text:match("%[features%]\n(.-)\n%[") or text:match("%[features%]\n(.*)")
    return section ~= nil and section:find('"' .. id .. '"', 1, true) ~= nil
end

hl.on("hyprland.start", function()
    hl.exec_cmd("zsh")

    -- After a crash (mars-hyprland restarted this Hyprland): the services get the new instance
    hl.exec_cmd(mars_libexec_dir .. "mars-desktop-recover")

    -- Dev mode: plugins built for an older Hyprland (updated without setup.sh) are rebuilt and
    -- loaded. A package ships no mars-plugins-repair, so there this does nothing.
    hl.exec_cmd(mars_libexec_dir .. "mars-plugins-repair")

    -- Held for as long as this Hyprland runs: logind leaves the keys to its own bindings
    hl.exec_cmd('systemd-inhibit --what=handle-power-key --who=Hyprland --why="Power key bound in bindings/media.lua" sleep infinity')
    hl.exec_cmd('systemd-inhibit --what=handle-lid-switch --who=Hyprland --why="Lid handled by mars-clamshell" sleep infinity')

    -- With the clipboard history off, mars-clipboard.service doesn't run (and so can't clear
    -- what an earlier session stored): clear it here, once per login
    if feature_off("clipboard") then
        hl.exec_cmd("cliphist wipe")
    end
end)
