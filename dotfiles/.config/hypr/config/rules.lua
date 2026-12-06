local suppressMaximizeRule = hl.window_rule({
    name  = "suppress-maximize-events",
    match = { class = ".*" },
    suppress_event = "maximize",
})

hl.window_rule({
    name = "fix-xwayland-drags",
    match = {
        class      = "^$",
        title      = "^$",
        xwayland   = true,
        float      = true,
        fullscreen = false,
        pin        = false,
    },
    no_focus = true,
})

hl.window_rule({
    name = "move-hyprland-run",
    match = { class = "hyprland-run" },
    move  = "20 monitor_h-120",
    float = true,
})

hl.window_rule({
    name  = "terminal-transparency",
    match = { class = "^kitty$" },
    opacity = "0.85 0.6",
})

hl.window_rule({
    name = "wifi-authentication-dialog",
    match = { title = "^Wi-Fi authentication$" },
    float = true,
    center = true,
    size = "430 300",
})

hl.layer_rule({
    match = { namespace = "^rofi$" },
    animation = "slide left",
})

hl.layer_rule({
    match = { namespace = "^hyprlandbattery-(quicksettings|calendar|wifi)$" },
    animation = "slide top",
})

-- Shell surfaces draw translucent "glass"; blur what is behind them. ignore_alpha keeps
-- fully transparent areas (EWW's full-screen click catchers, shadows) unblurred.
-- swaync is GTK4, which requests blur itself (swaync/style.css backdrop-filter);
-- Hyprland gives that precedence, so a rule here has no effect on it.
hl.layer_rule({
    name  = "glass-shell-surfaces",
    match = { namespace = "^(waybar|rofi|hyprlandbattery-(quicksettings|calendar|wifi))$" },
    blur  = true,
    ignore_alpha = 0.1,
})
