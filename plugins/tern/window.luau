--!strict
-- Window half: opens whodo, or goes to the one that is open, and puts the widget into the bar.

local function open(cx: WindowCx)
	for _, pane in cx.session:panes() do
		-- whodo gives its tab this title: "🐈‍⬛ 1 needs you · whodo".
		if string.find(pane.title, "🐈‍⬛ ", 1, true) == 1 and string.sub(pane.title, -5) == "whodo" then
			cx.layout:focus(pane.pane)
			return
		end
	end
	cx.layout:new_tab({ command = "whodo" })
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
