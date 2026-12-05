-- "auto" picks 1.5 here, leaving a 1280x720 logical desktop: tiled windows fall below
-- their minimum size and get squeezed, so pointer input no longer lines up with them.
hl.monitor({
    output   = "eDP-1",
    mode     = "preferred",
    position = "auto",
    scale    = 1.25,
})

hl.monitor({
    output   = "",
    mode     = "preferred",
    position = "auto",
    scale    = "auto",
})
