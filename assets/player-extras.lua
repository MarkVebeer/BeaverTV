-- What both control bars share: a line about what just happened, and the
-- offer to skip a part of the video. The app puts this file in the place of
-- the line `--@include player-extras.lua` (`playback::script`).
--
-- Uses from the script around it: W, H, ACCENT, NAME ("cattube" or "catfyn"),
-- rect, fit, text_width, clean, show_button, render, and bare (nothing but the
-- video shows).
--
--   NAME-toast TEXT        show a line for 2.5 s
--   NAME-skip offer LABEL  a part starts that can be skipped ("Skip intro")
--   NAME-skip hide         it is over
--   NAME-skip-now          to the app: the viewer wants to skip it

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
skip.button = { label = "Skip", group = "play", hidden = true, act = function() skip.now() end }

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
