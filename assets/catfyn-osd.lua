-- TV-style player controls for Catfyn's player (mpv): OK brings the
-- controls, OK again pauses, like a normal TV player. Loaded by Catfyn
-- with --script.
--
--   controls hidden:  OK / Up / Down  show the controls (Pause focused)
--                     Left / Right    scrub 10 s back / forward
--                     Back            stop
--   controls shown:   Left / Right    move over the buttons: Previous /
--                                     Next episode on the left (when there
--                                     is one), −10 s / Pause / +10 s in the
--                                     middle, Speed / Subtitles / Quality /
--                                     Audio / Stop right
--                     OK              press the button (Pause first)
--                     Up              focus the seek bar: Left / Right scrub
--                                     (10 s, 60 s when held), Down returns
--                     Back            hide the controls
--   The bar hides itself 4 s after the last key while playing; it stays
--   while paused.
--   Speed / Subtitles / Quality / Audio open a list drawn here: Up/Down move, OK
--   picks ("Off" first for subtitles), Back closes. Above the subtitles,
--   Left/Right change their size and delay, and above the qualities the
--   bandwidth. The app opens the video again for another quality:
--   `script-message catfyn-quality HEIGHT MBPS`. It says what is picked with the
--   same message, and with `catfyn-sounds [INDEX LABEL LANG yes|no]…` which
--   sounds there are when the video that plays has only one of them. External subtitle
--   files get their server names from --script-opts=catfyn_osd-subs=a;b.
--   Next episode: Catfyn's player loop decides everything (when
--   the credits start, the countdown, "Are you still watching?") and tells
--   this script what to draw with `script-message-to catfyn_osd
--   catfyn-card next LABEL LEFT [THUMB W H] | count LEFT | still LABEL
--   [THUMB W H] | hide`. While the card shows, Left / Right move between its two
--   buttons, OK presses one, Back cancels; the choice goes back as
--   `script-message catfyn-card-result play|cancel|continue|stop`. Every
--   key also sends `catfyn-input` (the "still watching" counter). New
--   subtitle names for the next episode arrive as `catfyn-subs A;B`.
--
-- Drawn as ASS on a 1920x1080 canvas (scaled by mpv), accent from
-- --script-opts=catfyn_osd-accent=RRGGBB.

local mp = require "mp"
local options = require "mp.options"
local assdraw = require "mp.assdraw"

local opts = { accent = "7c6cf0", subs = "" }
options.read_options(opts, "catfyn_osd")

-- Names for external subtitle tracks, in the order they were added.
local sub_names = {}
for name in string.gmatch(opts.subs, "[^;]+") do
    sub_names[#sub_names + 1] = name
end

local menu = nil -- { kind = "sub"|"audio", items = {...}, index = n }
local card = nil -- { kind = "next"|"still", label, left, focus, thumb }

local W, H = 1920, 1080
local shown = false
local focus = 1 -- index into visible_buttons(); set to Pause when shown
local on_bar = false -- the seek bar has focus
local scrubs = 0 -- consecutive scrubs while held: step grows
local hide_timer = nil
local tick_timer = nil

-- Where a jump goes, until mpv is there: the bar moves at once.
local seek_target = nil
local function position()
    return seek_target or mp.get_property_number("time-pos", 0)
end

local function seek(secs)
    local dur = mp.get_property_number("duration", 0)
    if dur > 0 then
        seek_target = math.max(0, math.min(dur, position() + secs))
    end
    mp.commandv("seek", secs, "relative")
end
mp.register_event("playback-restart", function() seek_target = nil end)
mp.register_event("start-file", function() seek_target = nil end)

local open_menu -- defined below (the buttons table refers to it)

local function episode(which)
    mp.commandv("script-message", "catfyn-episode", which)
end

-- Three groups: episodes on the left, playback in the middle, tracks on
-- the right. The episode buttons show only when there is one
-- (`catfyn-episodes PREV NEXT`, each "yes" or "no").
local pause_button = { label = "Pause", group = "play", act = function() mp.commandv("cycle", "pause") end }
local buttons = {
    { label = "Previous episode", short = "Previous", group = "ep", hidden = true, act = function() episode("prev") end },
    { label = "Next episode", short = "Next", group = "ep", hidden = true, act = function() episode("next") end },
    { label = "−10 s",            group = "play", act = function() seek(-10) end },
    pause_button,
    { label = "+10 s",            group = "play", act = function() seek(10) end },
    { label = "Subtitles",        group = "track", act = function() open_menu("sub") end },
    { label = "Quality",          group = "track", act = function() open_menu("quality") end },
    { label = "Audio",            group = "track", act = function() open_menu("audio") end },
    { label = "Stop",             group = "track", act = function() mp.commandv("script-message", "tv-back") end },
}

local function visible_buttons()
    local v = {}
    for _, b in ipairs(buttons) do
        if not b.hidden then v[#v + 1] = b end
    end
    return v
end

local function pause_index()
    for i, b in ipairs(visible_buttons()) do
        if b == pause_button then return i end
    end
    return 1
end

-- "RRGGBB" → ASS "&HBBGGRR&"
local function ass_rgb(hex)
    hex = hex:gsub("#", "")
    if #hex ~= 6 then hex = "7c6cf0" end
    return string.format("&H%s%s%s&", hex:sub(5, 6), hex:sub(3, 4), hex:sub(1, 2))
end
local ACCENT = ass_rgb(opts.accent)

local function clock(secs)
    if not secs or secs < 0 then secs = 0 end
    secs = math.floor(secs + 0.5)
    local h = math.floor(secs / 3600)
    local m = math.floor(secs % 3600 / 60)
    local s = secs % 60
    if h > 0 then
        return string.format("%d:%02d:%02d", h, m, s)
    end
    return string.format("%d:%02d", m, s)
end

local function rect(a, x, y, w, h, r)
    -- Rounded rectangle (r = corner radius) as an ASS drawing.
    a:round_rect_cw(x, y, x + w, y + h, math.min(r, w / 2, h / 2))
end

-- How wide the characters from space to "~" are in Inter SemiBold, in
-- hundredths of the font's em.
local WIDTHS = {
    25, 32, 52, 64, 65, 100, 66, 33, 37, 37, 54, 67, 32, 47, 32, 38, 66, 42, 62,
    64, 67, 61, 64, 58, 64, 64, 32, 33, 67, 67, 67, 54, 100, 73, 66, 74, 72, 61,
    59, 75, 75, 28, 58, 70, 57, 92, 76, 77, 65, 77, 65, 65, 66, 74, 73, 102, 72,
    71, 65, 37, 38, 37, 48, 47, 35, 57, 62, 58, 62, 59, 39, 63, 61, 26, 26, 57,
    26, 90, 61, 61, 62, 62, 40, 55, 35, 61, 59, 84, 57, 59, 57, 45, 36, 45, 67,
}

-- About how wide `t` is at the font size `size` (\fs), a bit too wide for
-- thinner text. An em is \fs / 1.21 in Inter.
local function text_width(t, size)
    local sum = 0
    for c in t:gmatch("[%z\1-\127\194-\244][\128-\191]*") do
        local b = c:byte()
        -- Other alphabets are wider, Asian characters fill the em.
        sum = sum + (WIDTHS[b - 31] or (b < 195 and 60) or (b < 198 and 68) or (b < 224 and 75) or 100)
    end
    return sum * size / 121
end

-- `t`, cut with "…" where it gets wider than `width`.
local function fit(t, size, width)
    if text_width(t, size) <= width then return t end
    while t ~= "" and text_width(t .. "…", size) > width do
        t = t:gsub("[%z\1-\127\194-\244][\128-\191]*$", "")
    end
    return t:gsub("%s+$", "") .. "…"
end

-- What is picked: a height or "original", and Mbps or "auto".
local quality = { height = "original", mbps = "auto" }
local sounds = {} -- of a video that the server converts

local render, render_menu, render_card, render_loading -- below

-- The app opens the video again (`catfyn-loading yes`), until it plays.
local loading = nil -- the timer that turns the dots

local function clean(t)
    t = (t or ""):gsub("[{}\\]", "")
    return t
end

-- Show or take away a button; the focus stays on the one it was on.
local function show_button(button, on)
    local focused = visible_buttons()[focus]
    button.hidden = not on
    focus = pause_index()
    for i, b in ipairs(visible_buttons()) do
        if b == focused then focus = i end
    end
end

local NAME = "catfyn"
local peek_timer = nil -- after a jump with the controls hidden, the bar alone shows
local function bare() return not (shown or menu or card) end
--@include player-extras.lua
table.insert(buttons, 6, speeds.button)
table.insert(buttons, 6, skip.button)

-- Everything drawn goes through here, so the Next episode card is drawn
-- over whatever else shows.
local function set_osd(text)
    if card then
        local c = assdraw.ass_new()
        render_card(c)
        text = (text ~= "" and (text .. "\n") or "") .. c.text
    end
    if skip.on_top() then
        local c = assdraw.ass_new()
        skip.render(c, peek_timer and 120 or 0)
        text = (text ~= "" and (text .. "\n") or "") .. c.text
    end
    if loading then
        local c = assdraw.ass_new()
        render_loading(c)
        text = (text ~= "" and (text .. "\n") or "") .. c.text
    end
    if toast then
        local c = assdraw.ass_new()
        render_toast(c, shown and 700 or 948)
        text = (text ~= "" and (text .. "\n") or "") .. c.text
    end
    -- The bold of the app is Inter SemiBold, a font of its own to mpv.
    text = text:gsub("\\b1", "\\fnInter SemiBold"):gsub("\\b0", "\\fnInter")
    mp.set_osd_ass(W, H, text)
end

local function load_done()
    if not loading then return end
    loading:kill()
    loading = nil
    render()
end
mp.register_script_message("catfyn-loading", function(on)
    load_done()
    if on == "yes" then
        loading = mp.add_periodic_timer(0.1, function() render() end)
        render()
    end
end)
mp.register_event("playback-restart", load_done)

-- Eight dots in a circle, and the light goes around.
render_loading = function(a)
    local now = math.floor(mp.get_time() * 10)
    a:new_event()
    a:append("{\\an7\\pos(0,0)\\bord0\\shad0\\1c&H101018&\\1a&H50&}")
    a:draw_start()
    rect(a, W / 2 - 90, H / 2 - 90, 180, 180, 40)
    a:draw_stop()
    for i = 0, 7 do
        local angle = i * math.pi / 4
        local x, y = W / 2 + 46 * math.cos(angle), H / 2 + 46 * math.sin(angle)
        a:new_event()
        a:append(string.format("{\\an7\\pos(0,0)\\bord0\\shad0\\1c&HFFFFFF&\\1a&H%02X&}", (now - i) % 8 * 30))
        a:draw_start()
        rect(a, x - 9, y - 9, 18, 18, 9)
        a:draw_stop()
    end
end

local function draw_shade(a)
    -- A dark band along the bottom with a soft top edge.
    a:new_event()
    a:append("{\\an7\\pos(0,0)\\bord0\\shad0\\blur80\\1c&H000000&\\1a&H48&}")
    a:draw_start()
    a:rect_cw(-200, 820, W + 200, H + 200)
    a:draw_stop()
end

local function draw_timeline(a, pos, dur)
    -- Progress track and fill.
    local tx, ty, tw, th = 120, 930, 1680, 8
    a:new_event()
    a:append("{\\an7\\pos(0,0)\\bord0\\shad0\\1c&HFFFFFF&\\1a&HB0&}")
    a:draw_start()
    rect(a, tx, ty, tw, th, 4)
    a:draw_stop()
    local frac = dur > 0 and math.max(0, math.min(1, pos / dur)) or 0
    a:new_event()
    a:append("{\\an7\\pos(0,0)\\bord0\\shad0\\1c" .. ACCENT .. "\\1a&H00&}")
    a:draw_start()
    rect(a, tx, ty, math.max(8, tw * frac), th, 4)
    a:draw_stop()
    -- Knob (bigger, with an accent and a white ring, while the bar has focus).
    local kr = on_bar and 14 or 10
    if on_bar then
        a:new_event()
        a:append("{\\an7\\pos(0,0)\\bord4\\shad0\\3c&HFFFFFF&\\3a&H00&\\1c" .. ACCENT .. "\\1a&H00&}")
        a:draw_start()
        a:round_rect_cw(tx + tw * frac - 22, ty - 18, tx + tw * frac + 22, ty + th + 18, 22)
        a:draw_stop()
    end
    a:new_event()
    a:append("{\\an7\\pos(0,0)\\bord0\\shad0\\1c&HFFFFFF&\\1a&H00&}")
    a:draw_start()
    a:round_rect_cw(tx + tw * frac - kr, ty + th / 2 - kr, tx + tw * frac + kr, ty + th / 2 + kr, kr)
    a:draw_stop()
    -- Times.
    a:new_event()
    a:append(string.format("{\\an7\\pos(120,950)\\bord0\\shad0\\fs28\\1c&HFFFFFF&\\1a&H30&}%s", clock(pos)))
    a:new_event()
    a:append(string.format("{\\an9\\pos(1800,950)\\bord0\\shad0\\fs28\\1c&HFFFFFF&\\1a&H30&}%s", clock(dur)))
end

render = function()
    subtitles.lift(shown)
    if not shown and not menu then
        local a = assdraw.ass_new()
        if peek_timer then
            draw_shade(a)
            draw_timeline(a, position(), mp.get_property_number("duration", 0))
        end
        set_osd(a.text)
        return
    end
    if not shown then
        local a = assdraw.ass_new()
        render_menu(a)
        set_osd(a.text)
        return
    end
    local pos = position()
    local dur = mp.get_property_number("duration", 0)
    local paused = mp.get_property_native("pause", false)
    local title = mp.get_property("media-title", "")
    pause_button.label = paused and "Play" or "Pause"

    local a = assdraw.ass_new()
    draw_shade(a)
    -- Title: "Series · S1:E3 · Name" becomes a small "Series · S1:E3"
    -- over the episode's name.
    local clean = title:gsub("[{}]", "")
    local series, ep, name = clean:match("^(.-) · (S%d+:E%d+) · (.+)$")
    if series then
        a:new_event()
        a:append("{\\an1\\pos(120,852)\\bord0\\shad0\\fs28\\1c&HFFFFFF&\\1a&H50&}" .. series .. " · " .. ep)
        clean = name
    end
    a:new_event()
    a:append("{\\an1\\pos(120,904)\\bord0\\shad0\\fs44\\b1\\1c&HFFFFFF&\\1a&H08&}" .. clean)
    -- When it ends, like a TV guide.
    if dur > 0 then
        local speed = mp.get_property_number("speed", 1)
        local ends = os.time() + math.max(0, dur - pos) / (speed > 0 and speed or 1)
        a:new_event()
        a:append("{\\an3\\pos(1800,904)\\bord0\\shad0\\fs28\\1c&HFFFFFF&\\1a&H40&}Ends at " .. os.date("%H:%M", math.floor(ends)))
    end
    draw_timeline(a, pos, dur)
    -- Buttons: episodes from the left edge, playback centred, tracks to
    -- the right edge.
    local size, pad, gap, bh = 28, 40, 16, 60
    local shown_buttons = visible_buttons()
    local labels, widths, start
    local function place(short)
        local group_w = { ep = 0, play = 0, track = 0 }
        labels, widths = {}, {}
        for i, b in ipairs(shown_buttons) do
            labels[i] = short and b.short or b.label
            widths[i] = text_width(labels[i], size) + pad
            group_w[b.group] = group_w[b.group] + widths[i] + (group_w[b.group] > 0 and gap or 0)
        end
        start = { ep = 120, play = (W - group_w.play) / 2, track = W - 120 - group_w.track }
        -- A long skip button would run into the tracks.
        start.play = math.min(start.play, start.track - gap - group_w.play)
        return start.ep + group_w.ep + gap <= start.play
    end
    -- Many buttons only fit with short names.
    if not place(false) then place(true) end
    local by = 992
    for i, b in ipairs(shown_buttons) do
        local x = start[b.group]
        start[b.group] = x + widths[i] + gap
        local focused = i == focus and not on_bar
        a:new_event()
        if focused then
            a:append("{\\an7\\pos(0,0)\\bord4\\shad0\\3c&HFFFFFF&\\3a&H00&\\1c" .. ACCENT .. "\\1a&H00&}")
        else
            a:append("{\\an7\\pos(0,0)\\bord0\\shad0\\1c&HFFFFFF&\\1a&HD8&}")
        end
        a:draw_start()
        rect(a, x, by, widths[i], bh, bh / 2)
        a:draw_stop()
        a:new_event()
        a:append(string.format("{\\an5\\pos(%d,%d)\\bord0\\shad0\\fs%d\\b%d\\1c&H%s&\\1a&H00&}%s",
            math.floor(x + widths[i] / 2), math.floor(by + bh / 2), size, focused and 1 or 0,
            focused and "101018" or "FFFFFF", labels[i]))
    end
    if menu then render_menu(a) end
    set_osd(a.text)
end

-- ---------------------------------------------------------------- menus

local function track_label(t, external_n)
    local label = t.title
    if (not label or label == "") and t.external and sub_names[external_n] then
        label = sub_names[external_n]
    end
    if not label or label == "" then
        label = t.lang and t.lang ~= "" and t.lang or ("Track " .. tostring(t.id))
    elseif t.lang and t.lang ~= "" and not label:lower():find(t.lang:lower(), 1, true) then
        label = label .. " (" .. t.lang .. ")"
    end
    if t.forced then label = label .. " · forced" end
    return label
end

local LIMITS = { "auto", "80", "40", "20", "15", "10", "8", "6", "4", "3", "2", "1" }

-- The first row of the quality menu. The app hears of it when the menu closes:
-- every change opens the video again.
local limit_row = {
    text = function()
        local m = menu and menu.mbps or quality.mbps
        return "Bandwidth:  ‹ " .. (m == "auto" and "Auto" or m .. " Mbps") .. " ›"
    end,
}
limit_row.turn = function(dir)
    -- OK takes it.
    if dir == 0 then return end
    local at = 1
    for i, m in ipairs(LIMITS) do
        if m == menu.mbps then at = i end
    end
    -- Right is more, and the most is no limit at all.
    menu.mbps = LIMITS[math.max(1, math.min(#LIMITS, at - dir))]
end

local function quality_items()
    local items = { { label = limit_row.text(), row = limit_row } }
    for _, h in ipairs({ "original", "1080", "720", "480" }) do
        items[#items + 1] = {
            label = h == "original" and "Original" or h .. "p",
            id = h,
            selected = h == quality.height,
        }
    end
    return items
end

local function ask_quality(height, mbps)
    if height == quality.height and mbps == quality.mbps then return end
    quality = { height = height, mbps = mbps }
    mp.commandv("script-message", "catfyn-quality", height, mbps)
    show_toast("Quality: " .. (height == "original" and "Original" or height .. "p")
        .. (mbps == "auto" and "" or " · " .. mbps .. " Mbps"))
end

-- Back also keeps a bandwidth that was changed.
local function close_menu()
    local closed = menu
    menu = nil
    if closed and closed.kind == "quality" then ask_quality(quality.height, closed.mbps) end
end

mp.register_script_message("catfyn-quality", function(height, mbps)
    quality = { height = height or "original", mbps = mbps or "auto" }
end)

mp.register_script_message("catfyn-sounds", function(...)
    local a = { ... }
    sounds = {}
    for i = 1, #a - 3, 4 do
        sounds[#sounds + 1] = {
            label = a[i + 1] ~= "" and a[i + 1] or "Track " .. a[i],
            index = a[i], lang = a[i + 2], selected = a[i + 3] == "yes",
        }
    end
end)

-- What the picture is now, for example "1080p".
local function picture()
    local w, h = mp.get_property_number("width", 0), mp.get_property_number("height", 0)
    local lines = math.max(h, w * 9 / 16)
    if lines <= 0 then return "" end
    for _, l in ipairs({ 480, 720, 1080, 1440, 2160 }) do
        if lines <= l * 1.05 then return " · now " .. l .. "p" end
    end
    return " · now " .. math.floor(lines + 0.5) .. "p"
end

local function build_menu(kind)
    local items = kind == "speed" and speeds.items() or kind == "quality" and quality_items() or {}
    local tracks = mp.get_property_native("track-list", {})
    local current = mp.get_property(kind == "sub" and "sid" or "aid", "no")
    if kind == "sub" then
        items[1] = { label = "Off", id = "no", selected = current == "no" }
    end
    local converted = kind == "audio" and #sounds > 0
    if converted then
        for i, s in ipairs(sounds) do items[i] = s end
    end
    local external_n = 0
    for _, t in ipairs(converted and {} or tracks) do
        if (kind == "sub" and t.type == "sub") or (kind == "audio" and t.type == "audio") then
            if t.external then external_n = external_n + 1 end
            items[#items + 1] = {
                label = track_label(t, external_n),
                id = tostring(t.id),
                selected = t.selected == true,
                lang = t.lang,
            }
        end
    end
    if kind == "sub" then subtitles.add_rows(items) end
    local index = nil
    for i, it in ipairs(items) do
        if it.selected or (not index and not it.row) then index = i end
    end
    return { kind = kind, items = items, index = index or 1, mbps = quality.mbps }
end

open_menu = function(kind)
    menu = build_menu(kind)
    if #menu.items == 0 then
        show_toast(kind == "sub" and "No subtitles in this video" or "No audio tracks")
        menu = nil
        return
    end
    render()
end

local function menu_pick()
    local it = menu.items[menu.index]
    if not it then menu = nil; render(); return end
    if it.row == limit_row then close_menu(); render(); return end
    if subtitles.turn(it, 0) then return end
    if menu.kind == "quality" then
        local mbps = menu.mbps
        menu = nil
        ask_quality(it.id, mbps)
        render()
        return
    end
    if menu.kind == "speed" then
        mp.set_property("speed", it.id)
    elseif menu.kind == "sub" then
        mp.set_property("sid", it.id)
        if it.id ~= "no" then mp.set_property("sub-visibility", "yes") end
        mp.commandv("script-message", "catfyn-track", "sub", it.id == "no" and "no" or "yes", it.lang or "")
        show_toast(it.id == "no" and "Subtitles off" or ("Subtitles: " .. it.label))
    else
        if it.index then
            mp.commandv("script-message", "catfyn-track", "audio", "yes", it.lang or "", it.index)
        else
            mp.set_property("aid", it.id)
            mp.commandv("script-message", "catfyn-track", "audio", "yes", it.lang or "")
        end
        show_toast("Audio: " .. it.label)
    end
    menu = nil
    render()
end

-- The list panel on the right (drawn over the bar).
render_menu = function(a)
    local px, py, pw = 1300, 140, 540
    local rh, visible = 66, 9
    local n = #menu.items
    local first = math.max(1, math.min(menu.index - visible + 1, n - visible + 1))
    if menu.index < first then first = menu.index end
    local shown_n = math.min(visible, n - first + 1)
    local ph = 96 + shown_n * rh + 24
    a:new_event()
    a:append("{\\an7\\pos(0,0)\\bord0\\shad0\\1c&H101018&\\1a&H28&}")
    a:draw_start()
    rect(a, px, py, pw, ph, 22)
    a:draw_stop()
    a:new_event()
    a:append(string.format("{\\an7\\pos(%d,%d)\\bord0\\shad0\\fs34\\b1\\1c&HFFFFFF&\\1a&H00&}%s",
        px + 32, py + 28, menu.kind == "quality" and "Quality" .. picture()
            or ({ sub = "Subtitles", audio = "Audio", speed = "Speed" })[menu.kind]))
    for row = 0, shown_n - 1 do
        local i = first + row
        local it = menu.items[i]
        local y = py + 96 + row * rh
        local focused = i == menu.index
        if focused then
            a:new_event()
            a:append("{\\an7\\pos(0,0)\\bord4\\shad0\\3c&HFFFFFF&\\3a&H00&\\1c" .. ACCENT .. "\\1a&H00&}")
            a:draw_start()
            rect(a, px + 16, y, pw - 32, rh - 8, 14)
            a:draw_stop()
        end
        if it.selected then
            a:new_event()
            a:append("{\\an7\\pos(0,0)\\bord0\\shad0\\1c&H" .. (focused and "101018" or "FFFFFF") .. "&\\1a&H00&}")
            a:draw_start()
            a:round_rect_cw(px + 38, y + (rh - 8) / 2 - 7, px + 52, y + (rh - 8) / 2 + 7, 7)
            a:draw_stop()
        end
        local label = it.label:gsub("[{}]", "")
        if #label > 34 then label = label:sub(1, 33) .. "…" end
        a:new_event()
        a:append(string.format("{\\an4\\pos(%d,%d)\\bord0\\shad0\\fs28\\b%d\\1c&H%s&\\1a&H00&}%s",
            px + 70, math.floor(y + (rh - 8) / 2), focused and 1 or 0,
            focused and "101018" or "FFFFFF", label))
    end
    if n > visible then
        a:new_event()
        a:append(string.format("{\\an9\\pos(%d,%d)\\bord0\\shad0\\fs22\\1c&HFFFFFF&\\1a&H60&}%d / %d",
            px + pw - 28, py + 40, menu.index, n))
    end
end

-- ------------------------------------------------------- next episode

-- The card sits bottom right (above the control bar when it shows).
local CW, CH = 720, 200
local TW, TH = 256, 144

local function card_box()
    local x = W - 56 - CW
    local y = H - 56 - CH
    if shown then y = y - 250 end
    return x, y
end

local function pill(a, x, y, w, h, label, focused)
    a:new_event()
    if focused then
        a:append("{\\an7\\pos(0,0)\\bord4\\shad0\\1c" .. ACCENT .. "\\1a&H00&\\3c&HFFFFFF&\\3a&H00&}")
    else
        a:append("{\\an7\\pos(0,0)\\bord1\\shad0\\1c&HFFFFFF&\\1a&HE6&\\3c&HFFFFFF&\\3a&HC8&}")
    end
    a:draw_start()
    rect(a, x, y, w, h, h / 2)
    a:draw_stop()
    a:new_event()
    a:append(string.format("{\\an5\\pos(%d,%d)\\bord0\\shad0\\fs26\\b%d\\1c&HFFFFFF&\\1a&H%s&}%s",
        x + w / 2, y + h / 2, focused and 1 or 0, focused and "00" or "30", label))
end

local thumb_at = nil -- where the thumbnail overlay was put (x, y)

local function place_thumb(x, y)
    if not card or not card.thumb then
        if thumb_at then mp.commandv("overlay-remove", 7); thumb_at = nil end
        return
    end
    local dims = mp.get_property_native("osd-dimensions") or {}
    local sx = (dims.w or W) / W
    local sy = (dims.h or H) / H
    local px, py = math.floor(x * sx), math.floor(y * sy)
    if thumb_at and thumb_at[1] == px and thumb_at[2] == py then return end
    local t = card.thumb
    mp.commandv("overlay-add", 7, px, py, t.path, 0, "bgra", t.w, t.h, t.w * 4)
    thumb_at = { px, py }
end

render_card = function(a)
    local x, y = card_box()
    -- Dark glass, a thin light edge, the frosted band along the top.
    a:new_event()
    a:append("{\\an7\\pos(0,0)\\bord1.5\\shad0\\1c&H241814&\\1a&H38&\\3c&HFFFFFF&\\3a&HB4&}")
    a:draw_start()
    rect(a, x, y, CW, CH, 28)
    a:draw_stop()
    -- Frost: faint layers from the top edge that add up to a soft fade.
    for k = 1, 4 do
        a:new_event()
        a:append("{\\an7\\pos(0,0)\\bord0\\shad0\\1c&HFFFFFF&\\1a&HFA&}")
        a:draw_start()
        rect(a, x + 1, y + 1, CW - 2, 22 * k, 27)
        a:draw_stop()
    end
    -- Thumbnail frame (the picture is an overlay placed on top of it).
    local tx, ty = x + 28, y + 28
    a:new_event()
    a:append("{\\an7\\pos(0,0)\\bord0\\shad0\\1c&H000000&\\1a&H60&}")
    a:draw_start()
    rect(a, tx, ty, TW, TH, 14)
    a:draw_stop()
    place_thumb(tx, ty)
    local cx = tx + TW + 28
    local cw = CW - (cx - x) - 28
    local heading, label, b1, b2
    if card.kind == "still" then
        heading = "Are you still watching?"
        b1, b2 = "Continue", "Stop"
    else
        heading = "Next episode in " .. tostring(card.left or 0)
        b1, b2 = "Play now", "Cancel"
    end
    label = fit(clean(card.label), 30, cw)
    a:new_event()
    a:append(string.format("{\\an7\\pos(%d,%d)\\bord0\\shad0\\fs24\\1c&HFFFFFF&\\1a&H50&}%s", cx, y + 26, heading))
    a:new_event()
    a:append(string.format("{\\an7\\pos(%d,%d)\\bord0\\shad0\\fs30\\b1\\1c&HFFFFFF&\\1a&H00&}%s", cx, y + 60, label))
    pill(a, cx, y + 124, 196, 52, b1, card.focus == 1)
    pill(a, cx + 210, y + 124, 160, 52, b2, card.focus == 2)
end

local function card_result(r)
    mp.commandv("script-message", "catfyn-card-result", r)
end

local function card_hide()
    card = nil
    place_thumb(0, 0)
end

mp.register_script_message("catfyn-card", function(cmd, a1, a2, a3, a4, a5)
    if cmd == "next" then
        local thumb = nil
        if a3 and a3 ~= "" and tonumber(a4) and tonumber(a5) then
            thumb = { path = a3, w = tonumber(a4), h = tonumber(a5) }
        end
        card = { kind = "next", label = a1, left = tonumber(a2) or 0, focus = 1, thumb = thumb }
        thumb_at = nil
    elseif cmd == "count" and card then
        card.left = tonumber(a1) or card.left
    elseif cmd == "still" then
        local thumb = card and card.thumb or nil
        if a2 and a2 ~= "" and tonumber(a3) and tonumber(a4) then
            thumb = { path = a2, w = tonumber(a3), h = tonumber(a4) }
        end
        card = { kind = "still", label = a1, focus = 1, thumb = thumb }
        thumb_at = nil
    elseif cmd == "hide" then
        card_hide()
    end
    render()
end)

-- The player loop says which episode buttons apply:
-- `catfyn-episodes PREV NEXT`, each "yes" or "no".
mp.register_script_message("catfyn-episodes", function(has_prev, has_next)
    show_button(buttons[1], has_prev == "yes")
    show_button(buttons[2], has_next == "yes")
    if shown then render() end
end)

-- Subtitle names of the next episode's external tracks (same player).
mp.register_script_message("catfyn-subs", function(names)
    sub_names = {}
    for name in string.gmatch(names or "", "[^;]+") do
        sub_names[#sub_names + 1] = name
    end
end)

local function card_ok()
    if card.kind == "still" then
        card_result(card.focus == 1 and "continue" or "stop")
    else
        card_result(card.focus == 1 and "play" or "cancel")
    end
end

local function card_move(dir)
    card.focus = (dir < 0) and 1 or 2
    render()
end

-- Every key counts as "someone is watching".
local function notify()
    mp.commandv("script-message", "catfyn-input")
end

local function stop_timers()
    if hide_timer then hide_timer:kill(); hide_timer = nil end
    if tick_timer then tick_timer:kill(); tick_timer = nil end
end

local function hide()
    shown = false
    menu = nil
    on_bar = false
    scrubs = 0
    stop_timers()
    render()
end

local scrub_timer = nil
local function arm_hide()
    if hide_timer then hide_timer:kill() end
    hide_timer = mp.add_timeout(4, function()
        if menu then arm_hide() return end
        if not mp.get_property_native("pause", false) then hide() end
    end)
    -- A pause in scrubbing ends the held-key acceleration.
    if scrub_timer then scrub_timer:kill() end
    scrub_timer = mp.add_timeout(0.4, function() scrubs = 0 end)
end

-- Jump and show where to: on the controls, or on the bar alone.
local function jump(secs)
    seek(secs)
    if shown then
        arm_hide()
    else
        if peek_timer then peek_timer:kill() end
        peek_timer = mp.add_timeout(1.5, function()
            peek_timer = nil
            render()
        end)
    end
    render()
end

local function show()
    -- Coming up from hidden (OK, an arrow, or a pause from a media key):
    -- focus starts on Play / Pause.
    if not shown then
        focus = pause_index()
        on_bar = false
    end
    shown = true
    render()
    if not tick_timer then
        tick_timer = mp.add_periodic_timer(0.5, render)
    end
    arm_hide()
end

local function on_ok()
    notify()
    if card then card_ok(); return end
    if skip.on_top() then skip.now(); return end
    if menu then menu_pick(); return end
    if not shown then
        focus = pause_index()
        show()
        return
    end
    if on_bar then
        mp.commandv("cycle", "pause")
    else
        local b = visible_buttons()[focus]
        if b then b.act() end
    end
    render()
    arm_hide()
end

-- Scrubbing on the bar: 10 s a press, 60 s once it has been held a while.
local function scrub(dir)
    scrubs = scrubs + 1
    seek(dir * (scrubs > 6 and 60 or 10))
    render()
    arm_hide()
end

local function on_left()
    notify()
    if card then card_move(-1); return end
    if menu then subtitles.turn(menu.items[menu.index], -1); return end
    if shown and on_bar then
        scrub(-1)
    elseif shown then
        focus = (focus - 2) % #visible_buttons() + 1
        render()
        arm_hide()
    else
        jump(-10)
    end
end

local function on_right()
    notify()
    if card then card_move(1); return end
    if menu then subtitles.turn(menu.items[menu.index], 1); return end
    if shown and on_bar then
        scrub(1)
    elseif shown then
        focus = focus % #visible_buttons() + 1
        render()
        arm_hide()
    else
        jump(10)
    end
end

local function on_up()
    notify()
    if card then return end
    if menu then
        menu.index = (menu.index - 2) % #menu.items + 1
        render()
        return
    end
    if not shown then
        focus = pause_index()
        show()
    elseif not on_bar then
        on_bar = true
        scrubs = 0
        render()
        arm_hide()
    else
        hide()
    end
end

local function on_down()
    notify()
    if card then return end
    if menu then
        menu.index = menu.index % #menu.items + 1
        render()
        return
    end
    if not shown then
        focus = pause_index()
        show()
    elseif on_bar then
        on_bar = false
        render()
        arm_hide()
    else
        arm_hide()
    end
end

local function on_back()
    notify()
    if card then card_result("cancel"); return end
    if skip.on_top() then skip.close(); render(); return end
    if menu then close_menu(); render(); return end
    if shown then hide() else mp.commandv("script-message", "tv-back") end
end

-- The menu button opens the control bar, and closes what is open.
local function on_menu()
    if card or menu or shown then on_back() else show() end
end

for _, k in ipairs({ "ENTER", "KP_ENTER", "SPACE" }) do
    mp.add_forced_key_binding(k, "catfyn-ok-" .. k, on_ok)
end
mp.add_forced_key_binding("LEFT", "catfyn-left", on_left, { repeatable = true })
mp.add_forced_key_binding("RIGHT", "catfyn-right", on_right, { repeatable = true })
mp.add_forced_key_binding("REWIND", "catfyn-rewind", function() jump(-10) end, { repeatable = true })
mp.add_forced_key_binding("FORWARD", "catfyn-forward", function() jump(10) end, { repeatable = true })
mp.add_forced_key_binding("UP", "catfyn-up", on_up)
mp.add_forced_key_binding("DOWN", "catfyn-down", on_down)
mp.add_forced_key_binding("ESC", "catfyn-back", on_back)
mp.add_forced_key_binding("BS", "catfyn-back-bs", on_back)
mp.add_forced_key_binding("MENU", "catfyn-menu", on_menu)
-- mpv's default double-click binding takes the video out of full screen.
mp.add_forced_key_binding("MBTN_LEFT_DBL", "catfyn-no-fullscreen", function() end)
-- Media keys keep working (tv-player); the bar follows pause.
mp.observe_property("pause", "native", function(_, paused)
    if paused and not held then show() elseif shown then arm_hide() end
    render()
end)

-- mpv stays open between videos, so each one starts with a clean screen.
mp.register_event("start-file", function()
    subtitles.new_video()
    card_hide()
    hide()
end)
