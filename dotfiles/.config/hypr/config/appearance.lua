hl.config({
    general = {
        gaps_in  = 5,
        gaps_out = 20,

        border_size = 2,

        col = {
            active_border   = "rgba(89dcebcc)",
            inactive_border = "rgba(45475a88)",
        },

        resize_on_border = true,
        allow_tearing = false,
        layout = "dwindle",
    },

    decoration = {
        rounding       = 10,
        rounding_power = 2,

        active_opacity   = 1.0,
        inactive_opacity = 1.0,

        shadow = {
            enabled      = true,
            range        = 18,
            render_power = 3,
            offset       = "0 6",
            color        = 0x55000000,
        },

        -- Glass surfaces (bar, panels, notifications, launcher) rely on this blur; see rules.lua.
        blur = {
            enabled    = true,
            size       = 8,
            passes     = 3,
            vibrancy   = 0.3,
            vibrancy_darkness = 0.2,
            brightness = 0.95,
            noise      = 0.015,
            popups     = true,
            new_optimizations = true,
        },
    },

    misc = {
        force_default_wallpaper = -1,
        disable_hyprland_logo   = false,
        -- Follow activation requests (notification clicks, opened links) instead of only marking the workspace urgent.
        focus_on_activate       = true,
    },
})
