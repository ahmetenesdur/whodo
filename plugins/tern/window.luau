--!strict
-- Window half: opens whodo, or goes to the one that is open, and puts the widget into the bar.

-- On this computer, or on the one whose session is shown: a whodo elsewhere shows other agents.
local function go(cx: WindowCx, host: ManagedHost)
	local here = host.panes
	for _, pane in cx.session:panes() do
		-- whodo gives its tab this title: "🐈‍⬛ 1 needs you · whodo"; the demo's ends with "--demo".
		local ours = string.find(pane.title, "🐈‍⬛ ", 1, true) == 1 and string.sub(pane.title, -5) == "whodo"
		if ours and table.find(here, pane.pane) then
			cx.layout:focus(pane.pane)
			return
		end
	end
	if host.current then
		cx.layout:new_tab({ command = "whodo" })
	else
		cx.hosts:terminal("local", { command = "whodo" })
	end
end

local function open(cx: WindowCx)
	local shown = cx.hosts:current()
	if shown.kind == "local" then
		return go(cx, shown)
	end
	-- The widget is the one of the computer shown, if the plugin runs there, else the one of this computer.
	cx.hosts:send(nil, "there?", { timeout_ms = 2000 }):next(function(_, err, cx)
		if cx.hosts:current().id ~= shown.id then
			return -- the user went to another computer meanwhile
		end
		for _, host in cx.hosts:list() do
			if if err then host.kind == "local" else host.current then
				return go(cx, host)
			end
		end
	end)
end

tern.command({
	id = "open",
	title = "Open whodo",
	icon = "cat",
	run = open,
})

tern.command({
	id = "place",
	title = "Add whodo to the widget bar",
	icon = "cat",
	run = function(cx)
		local placed = cx.settings:get("widgets") or {}
		for _, widget in placed do
			if widget.id == "whodo/needs" then
				cx.settings:set("widgets_hidden", false)
				cx:toast("info", "whodo is in the widget bar already")
				return
			end
		end
		table.insert(placed, { id = "whodo/needs" })
		cx.settings:set_many({ widgets = placed, widgets_hidden = false })
	end,
})
