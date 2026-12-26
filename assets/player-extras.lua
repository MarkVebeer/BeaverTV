-- What both control bars share: how things move and fade, a line about what
-- just happened, the offer to skip a part of the video, the size and delay of
-- the subtitles, the upscaling, and the speed. The app puts this file in the place of the line
-- `--@include player-extras.lua` (`playback::script`).
--
-- It uses from the script around it: open_menu, W, H, ACCENT, NAME ("cattube"
-- or "catfyn"), rect, fit, text_width, clean, show_button, render, and bare
-- (nothing but the video shows).
--
--   NAME-toast TEXT        show a line for 2.5 s
--   NAME-skip offer LABEL  a part starts that can be skipped ("Skip intro")
--   NAME-skip hide         it is over
--   NAME-skip-now          to the app: the viewer wants to skip it
--   NAME-subtitle-size N   to the app: keep this size (mpv's sub-scale)
--   NAME-upscaling MODE    to the app: off, fast, best or sharp
--   tv-upscaling MODE      what is on, also when the app changed it
--   tv-toast TEXT          the same as NAME-toast, from either section

-- One step of a spring that lands without overshoot, as fast as the ones of the
-- app (tv-ui, `motion::FOCUS`). A new target in the middle of a movement keeps
-- the speed. False once it rests.
local function advance(s, dt, tolerance)
    local omega = 26
    local d = s.value - s.target
    local c = s.speed + omega * d
    local decay = math.exp(-omega * dt)
    s.value = s.target + (d + c * dt) * decay
    s.speed = (s.speed - omega * c * dt) * decay
    if math.abs(s.value - s.target) < tolerance and math.abs(s.speed) < tolerance * 10 then
        s.value, s.speed = s.target, 0
        return false
    end
    return true
end

-- An ASS alpha for an opacity of 0 to 1.
local function alpha(opacity)
    return string.format("&H%02X&", math.floor(255 * (1 - math.max(0, math.min(1, opacity))) + 0.5))
end

local toast = nil -- { text, timer }

local function show_toast(text)
    if toast then toast.timer:kill() end
    toast = { text = text or "", timer = mp.add_timeout(2.5, function()
        toast = nil
        render()
    end) }
    render()
end
mp.register_script_message(NAME .. "-toast", show_toast)
mp.register_script_message("tv-toast", show_toast)

local function render_toast(a, y)
    local w = math.min(1500, text_width(toast.text, 27) + 96)
    local x, h = (W - w) / 2, 72
    a:new_event()
    a:append("{\\an7\\pos(0,0)\\bord1.5\\shad0\\3c&HFFFFFF&\\3a&HDB&\\1c&H2A1E1C&\\1a&H0F&}")
    a:draw_start()
    rect(a, x, y, w, h, h / 2)
    a:draw_stop()
    a:new_event()
    a:append("{\\an7\\pos(0,0)\\bord0\\shad0\\1c" .. ACCENT .. "\\1a&H00&}")
    a:draw_start()
    rect(a, x + 33, y + h / 2 - 6, 12, 12, 6)
    a:draw_stop()
    a:new_event()
    a:append(string.format("{\\an4\\pos(%d,%d)\\bord0\\shad0\\fs27\\1c&HFFFFFF&\\1a&H08&}%s",
        x + 60, y + h / 2, fit(clean(toast.text), 27, w - 84)))
end

-- The popup is there for a while, then only the button on the control bar.
local SKIP_SECS = 10
local skip = { label = nil, popup = false, since = 0, timer = nil }
skip.button = { label = "Skip", icon = "skip", group = "play", hidden = true, act = function() skip.now() end }

function skip.close()
    skip.popup = false
    if skip.timer then skip.timer:kill(); skip.timer = nil end
end

function skip.hide()
    skip.close()
    skip.label = nil
    show_button(skip.button, false)
end

function skip.now()
    skip.hide()
    mp.commandv("script-message", NAME .. "-skip-now")
    render()
end

function skip.offer(label)
    skip.close()
    skip.label, skip.popup, skip.since = label, true, mp.get_time()
    skip.button.label = label
    show_button(skip.button, true)
    skip.timer = mp.add_periodic_timer(1 / 30, function()
        if mp.get_time() - skip.since >= SKIP_SECS then skip.close() end
        render()
    end)
end

-- The popup is on screen, so OK and Back are for it.
function skip.on_top()
    return skip.popup and bare()
end

mp.register_event("start-file", skip.hide)
mp.register_script_message(NAME .. "-skip", function(cmd, label)
    if cmd == "offer" then skip.offer(label or "Skip") else skip.hide() end
    render()
end)

-- Bottom right, above the progress bar when that shows (`lift`).
function skip.render(a, lift)
    local t = mp.get_time() - skip.since
    local come = 1 - (1 - math.min(1, t / 0.25)) ^ 3
    local tw = text_width(skip.label, 32)
    local w, h = tw + 170, 84
    local x, y = W - 72 - w + 60 * (1 - come), H - 88 - h - lift
    local function a8(opacity) return string.format("&H%02X&", math.floor(255 * (1 - opacity * come) + 0.5)) end
    local function layer(tags, out)
        a:new_event()
        a:append("{\\an7\\pos(0,0)\\bord0\\shad0" .. tags .. "}")
        a:draw_start()
        rect(a, x - out, y - out, w + 2 * out, h + 2 * out, h / 2 + out)
        a:draw_stop()
    end
    layer("\\blur24\\1c" .. ACCENT .. "\\1a" .. a8(0.7), 6)
    layer("\\1c&HFFFFFF&\\1a" .. a8(1), 5)
    layer("\\1c&H1C1210&\\1a" .. a8(1), 0)
    -- The accent colour runs out with the time.
    local left = math.max(0, 1 - t / SKIP_SECS)
    a:new_event()
    a:append(string.format("{\\an7\\pos(0,0)\\bord0\\shad0\\clip(%d,%d,%d,%d)\\1c%s\\1a%s}",
        x, y, x + w * left, y + h, ACCENT, a8(1)))
    a:draw_start()
    rect(a, x, y, w, h, h / 2)
    a:draw_stop()
    a:new_event()
    a:append(string.format("{\\an4\\pos(%.1f,%.1f)\\bord0\\shad0\\fs32\\b1\\1c&HFFFFFF&\\1a%s}%s",
        x + 38, y + h / 2, a8(1), clean(skip.label)))
    -- The button to press.
    a:new_event()
    a:append("{\\an7\\pos(0,0)\\bord0\\shad0\\1c&HFFFFFF&\\1a" .. a8(1) .. "}")
    a:draw_start()
    rect(a, x + w - 98, y + 18, 72, h - 36, 24)
    a:draw_stop()
    a:new_event()
    a:append(string.format("{\\an5\\pos(%.1f,%.1f)\\bord0\\shad0\\fs26\\b1\\1c&H1C1210&\\1a%s}OK",
        x + w - 62, y + h / 2, a8(1)))
end

-- The first rows of the subtitle menu. Left and Right change them, and the
-- video behind the menu shows it at once. The app keeps the size. The delay
-- is only for this video.
local subtitles = {}
local SUB_SIZES = { { "Small", 0.8 }, { "Normal", 1 }, { "Large", 1.25 }, { "Extra large", 1.5 } }

local function sub_size()
    local now, best = mp.get_property_number("sub-scale", 1), 1
    for i, s in ipairs(SUB_SIZES) do
        if math.abs(s[2] - now) < math.abs(SUB_SIZES[best][2] - now) then best = i end
    end
    return best
end

local function sub_delay()
    return math.floor(mp.get_property_number("sub-delay", 0) * 10 + 0.5)
end

local size_row = {
    text = function() return "Size:  ‹ " .. SUB_SIZES[sub_size()][1] .. " ›" end,
    -- OK goes around.
    turn = function(dir)
        local i = sub_size()
        i = dir == 0 and i % #SUB_SIZES + 1 or math.max(1, math.min(#SUB_SIZES, i + dir))
        mp.set_property_number("sub-scale", SUB_SIZES[i][2])
        mp.commandv("script-message", NAME .. "-subtitle-size", tostring(SUB_SIZES[i][2]))
    end,
}
local delay_row = {
    text = function()
        local d = sub_delay()
        return string.format("Delay:  ‹ %s%.1f s ›", d > 0 and "+" or "", d / 10)
    end,
    -- OK takes it back.
    turn = function(dir)
        mp.set_property_number("sub-delay", dir == 0 and 0 or (sub_delay() + dir) / 10)
    end,
}

-- Put the rows above the tracks, unless "Off" is all there is.
function subtitles.add_rows(items)
    if #items < 2 then return end
    for i, row in ipairs({ size_row, delay_row }) do
        table.insert(items, i, { label = row.text(), row = row })
    end
end

-- A key on the selected item: Left (-1), Right (1) or OK (0). False when it
-- is not one of the rows.
function subtitles.turn(item, dir)
    if not item or not item.row then return false end
    item.row.turn(dir)
    item.label = item.row.text()
    render()
    return true
end

function subtitles.new_video()
    mp.set_property_number("sub-delay", 0)
end

-- The first row of the quality menu: a sharper way to make a small picture
-- large. The video behind the menu shows the difference at once. The app keeps
-- the choice, and takes a lighter way when the graphics card is too slow.
local upscaling = { modes = { { "off", "Off" }, { "fast", "Fast" }, { "best", "Best" }, { "sharp", "Sharp" } }, at = 1, last = 3 }

function upscaling.text()
    return "Upscaling:  ‹ " .. upscaling.modes[upscaling.at][2] .. " ›"
end

-- OK turns it off and on.
function upscaling.turn(dir)
    local at = upscaling.at + dir
    if dir == 0 then at = upscaling.at == 1 and upscaling.last or 1 end
    at = math.max(1, math.min(#upscaling.modes, at))
    if at == upscaling.at then return end
    upscaling.at = at
    if at > 1 then upscaling.last = at end
    mp.commandv("script-message", NAME .. "-upscaling", upscaling.modes[at][1])
end

function upscaling.add_row(items)
    table.insert(items, 1, { label = upscaling.text(), row = upscaling })
end

mp.register_script_message("tv-upscaling", function(mode)
    for i, m in ipairs(upscaling.modes) do
        if m[1] == mode then upscaling.at = i end
    end
    if upscaling.at > 1 then upscaling.last = upscaling.at end
end)

-- They move up above the controls while those show. `sub-pos` moves a line that
-- is on screen already, `sub-margin-y` only the next one.
function subtitles.lift(up)
    local want = up and 67 or 100
    if mp.get_property_number("sub-pos", want) ~= want then
        mp.set_property_number("sub-pos", want)
    end
end

-- The codes that files use for a language, by the name the menus show.
local LANGUAGES = {}
for codes, name in pairs({
    ["en eng"] = "English",
    ["hu hun"] = "Hungarian",
    ["de deu ger"] = "German",
    ["fr fra fre"] = "French",
    ["es spa"] = "Spanish",
    ["it ita"] = "Italian",
    ["pt por"] = "Portuguese",
    ["nl nld dut"] = "Dutch",
    ["pl pol"] = "Polish",
    ["cs ces cze"] = "Czech",
    ["sk slk slo"] = "Slovak",
    ["sl slv"] = "Slovenian",
    ["hr hrv"] = "Croatian",
    ["sr srp"] = "Serbian",
    ["bs bos"] = "Bosnian",
    ["ro ron rum"] = "Romanian",
    ["bg bul"] = "Bulgarian",
    ["el ell gre"] = "Greek",
    ["tr tur"] = "Turkish",
    ["uk ukr"] = "Ukrainian",
    ["ru rus"] = "Russian",
    ["sv swe"] = "Swedish",
    ["no nor nb nob nn nno"] = "Norwegian",
    ["da dan"] = "Danish",
    ["fi fin"] = "Finnish",
    ["is isl ice"] = "Icelandic",
    ["et est"] = "Estonian",
    ["lv lav"] = "Latvian",
    ["lt lit"] = "Lithuanian",
    ["he heb"] = "Hebrew",
    ["ar ara"] = "Arabic",
    ["fa fas per"] = "Persian",
    ["hi hin"] = "Hindi",
    ["ta tam"] = "Tamil",
    ["te tel"] = "Telugu",
    ["th tha"] = "Thai",
    ["vi vie"] = "Vietnamese",
    ["id ind"] = "Indonesian",
    ["ms msa may"] = "Malay",
    ["zh zho chi"] = "Chinese",
    ["ja jpn"] = "Japanese",
    ["ko kor"] = "Korean",
    ["ca cat"] = "Catalan",
    ["la lat"] = "Latin",
}) do
    for code in codes:gmatch("%a+") do LANGUAGES[code] = name end
end

-- The name of a track's language, "pt-BR" included. Nothing without one.
local function language(code)
    if not code or code == "" or code == "und" then return nil end
    return LANGUAGES[code:lower():match("^%a+")] or code
end

-- The button for the speed, and what its menu offers. The button shows
-- it instead of the icon when it is not the normal one ("1.5×").
local speeds = {}
speeds.button = { label = "Speed", icon = "speed", group = "track", act = function() open_menu("speed") end }

function speeds.items()
    local now, items = mp.get_property_number("speed", 1), {}
    for _, sp in ipairs({ 0.25, 0.5, 0.75, 1, 1.25, 1.5, 1.75, 2, 3 }) do
        items[#items + 1] = {
            label = sp == 1 and "Normal" or (tostring(sp) .. "×"),
            id = tostring(sp),
            selected = math.abs(sp - now) < 0.001,
        }
    end
    return items
end

mp.observe_property("speed", "number", function(_, sp)
    local normal = not sp or math.abs(sp - 1) < 0.001
    speeds.button.label = normal and "Speed" or string.format("Speed %g×", sp)
    speeds.button.value = not normal and string.format("%g×", sp) or nil
end)

-- The app pauses a video while the screen changes its rate (`tv-hold yes` and
-- `no`). That is not the viewer's pause, so the controls stay away.
local held = false
mp.register_script_message("tv-hold", function(on) held = on == "yes" end)
