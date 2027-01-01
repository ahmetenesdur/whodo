--!strict
-- Host half: runs `whodo --watch` and shows what it says in the widget bar. It only reads: whodo takes no orders here.
-- Agents in Tern are left out, since Tern itself tells about them; only what they load the computer with is told.

type Agent = {
	id: string,
	name: string,
	tool: string,
	place: string,
	machine: string,
	kind: string,
	since: number,
	-- A whodo before 1.5 does not tell these.
	state: string?,
	doing: string?,
	finish: number?,
	cpu: number?,
	agent: string?,
	server: string?,
	-- Finished since the user looked at whodo last; a whodo before 1.6 does not tell.
	fresh: boolean?,
	-- How much it has left undone of its own to-do list; a whodo before 1.13 does not tell.
	left: number?,
}
type Computer = { name: string, cpu: number, others: { { any } } }
type Line = {
	v: number,
	needs: { Agent },
	maybe: { Agent },
	working: { [string]: number },
	unseen: { string },
	-- A whodo before 1.5 does not tell these.
	rest: { Agent }?,
	computers: { Computer }?,
}
type Row = WidgetCardRow
type Load = { name: string, cpu: number, place: string }

local OPEN = "plugin.whodo.open"
local HOME = "https://github.com/ahmetenesdur/whodo"
local TOOLS = { claude = "Claude Code", codex = "Codex", opencode = "OpenCode", omp = "omp" }
local KINDS = { permission = "asks for permission", question = "asks a question" }
-- A card is a look, not a list to scroll: so many agents, and so many windows.
local AGENTS, WINDOWS = 5, 14
-- Percent: from when on it is worth telling that the computer is busy, and with what.
local BUSY, HEAVY = 50, 10
-- Seconds. With a whodo before 1.6, who finished before a day is left to it.
local DAY = 86400

local now: Line? = nil
-- What the widget shows. It is made when something changes, so that `render` only hands it out.
local view: WidgetView
-- What the user marked as seen here: by the id of the agent, which finish of it. No time could tell that: a server may be away
-- for a while and come back with an earlier one. `from`: an hour before the first start, for a whodo before 1.6.
local seen: { from: number, done: { [string]: { finish: number?, since: number } } } = tern.kv.get("seen") or { from = os.time() - 3600, done = {} }
tern.kv.set("seen", seen)
-- Who the last cards told as finished, by the id of the row with "Seen": when the click arrives, there may be more.
local offers: { [string]: { Agent } } = {}
local round = 0

local function lasted(since: number): string
	local minutes = math.max(0, (os.time() - since) // 60)
	if minutes < 1 then
		return "just now"
	elseif minutes < 60 then
		return `{minutes} min`
	elseif minutes < 48 * 60 then
		return `{minutes // 60} h`
	end
	return `{minutes // 1440} days`
end

-- Tern leaves out a row with more than 200 characters, and a line has room for fewer than 100.
local function cut(text: string): string
	local at = utf8.offset(text, 100)
	return if at ~= nil and at <= #text then string.sub(text, 1, at - 1) .. "…" else text
end

local function called(one: Agent): string
	return if one.name ~= "" then cut(one.name) else "A session"
end

-- `stopped`: those that have finished, and those that have left something undone.
local function count(needs: number, maybe: number, stopped: { Agent }, busy: number): { string }
	local parts = {}
	if needs > 0 then
		table.insert(parts, if needs == 1 then "1 needs you" else `{needs} need you`)
	end
	if maybe > 0 then
		table.insert(parts, `{maybe} may need you`)
	end
	local early = 0
	for _, one in stopped do
		early += if (one.left or 0) > 0 then 1 else 0
	end
	if early > 0 then
		table.insert(parts, `{early} left unfinished`)
	end
	if #stopped > early then
		table.insert(parts, `{#stopped - early} finished`)
	end
	if busy > 0 then
		table.insert(parts, `{busy} working`)
	end
	return parts
end

-- Whether a line has all that is read here.
local function fits(line: any): boolean
	for _, key in { "needs", "maybe", "working", "unseen" } do
		if type(line[key]) ~= "table" then
			return false
		end
	end
	return line.v == 1
end

local function outside(all: { Agent }): { Agent }
	local found: { Agent } = {}
	for _, one in all do
		if one.place ~= "Tern" then
			table.insert(found, one)
		end
	end
	return found
end

-- Whose finish the user has not seen, here or in whodo: those that have left something undone, then the others, the latest first.
local function finished(line: Line): { Agent }
	local done: { Agent } = {}
	local from = math.max(seen.from, os.time() - DAY)
	for _, one in outside(line.rest or {}) do
		local known = seen.done[one.id]
		local isNew = if one.fresh ~= nil then one.fresh else one.since > from
		if one.state == "done" and isNew and (known == nil or known.finish ~= one.finish) then
			table.insert(done, one)
		end
	end
	table.sort(done, function(a: Agent, b: Agent)
		local first, second = (a.left or 0) > 0, (b.left or 0) > 0
		if first ~= second then
			return first
		end
		return a.since > b.since
	end)
	return done
end

-- The id of the row that offers to mark these as seen: the same for the same ones, since each change goes to every window.
local function offer(done: { Agent }): string
	local last = offers[`finished-{round}`] or {}
	local same = #last == #done
	for i, one in done do
		same = same and last[i].id == one.id and last[i].finish == one.finish
	end
	if not same then
		round += 1
		offers[`finished-{round}`] = done
		offers[`finished-{round - 9}`] = nil
	end
	return `finished-{round}`
end

-- A window for everyone, as in whodo: the light is on where somebody needs the user.
local function street(needs: { Agent }, others: { { Agent } }): Row
	local all = table.clone(needs)
	for _, some in others do
		table.move(some, 1, #some, #all + 1, all)
	end
	local series: { WidgetCardBar | number } = {}
	for i = 1, math.min(#all, WINDOWS) do
		local one, lit = all[i], i <= #needs
		table.insert(series, {
			value = if lit then 1 else 0.55 + 0.15 * (#one.name % 3),
			title = if one.doing == "" then called(one) else `{called(one)}: {cut(one.doing or "")}`,
			tone = if lit then "warn" else "muted",
		})
	end
	return { label = "Agents outside Tern", text = tostring(#all), chart = { series = series, max = 1 } }
end

-- Who needs the user, or may: the name with the time at its right, and a line for what it is.
local function ask(card: { Row }, one: Agent, sure: boolean)
	local where = if one.machine ~= "" then `{one.place} on {one.machine}` else one.place
	local what = if sure
		then KINDS[one.kind] or "needs you"
		elseif one.state == "stuck" then "may be stuck"
		elseif one.doing == "Has a question" then "ended with a question"
		else "may need you"
	local name: Row = { text = called(one), label = if one.since > 0 then lasted(one.since) else nil, heading = true }
	local agent, server = one.agent or "", one.server or ""
	-- Paseo opens an agent by these two ids. Tern leaves out a row whose ids have more than 64 characters.
	if string.match(`{agent}/{server}`, "^[%w_-]+/[%w_-]+$") and math.max(#agent, #server) <= 64 then
		name.id, name.actions = agent, { { id = server, label = "Open" } }
	end
	table.insert(card, name)
	table.insert(card, { text = cut(`{TOOLS[one.tool] or one.tool} in {where} {what}`), tone = if sure then "warn" else nil })
end

-- What keeps this computer busy, if it is: also an agent in Tern, which does not tell that itself.
local function load(card: { Row }, line: Line)
	for _, computer in line.computers or {} do
		if computer.name ~= "" or computer.cpu < BUSY then
			continue
		end
		local loads: { Load } = {}
		for _, other in computer.others do
			table.insert(loads, { name = cut(other[1]), cpu = other[2], place = "" })
		end
		for _, some in { line.needs, line.maybe, line.rest or {} } do
			for _, one in some do
				if one.machine == "" then
					table.insert(loads, { name = called(one), cpu = one.cpu or 0, place = if one.place == "Tern" then "in Tern · " else "" })
				end
			end
		end
		table.sort(loads, function(a: Load, b: Load)
			return a.cpu > b.cpu
		end)
		for i = 1, math.min(3, #loads) do
			if loads[i].cpu < HEAVY then
				break
			elseif i == 1 then
				table.insert(card, { heading = true, text = "This computer", label = `{computer.cpu}% busy` })
			end
			table.insert(card, { label = loads[i].name, text = `{loads[i].place}{loads[i].cpu}%` })
		end
	end
end

local function look(line: Line): WidgetView
	local needs, maybe, done = outside(line.needs), outside(line.maybe), finished(line)
	local busy: { Agent } = {}
	for _, one in outside(line.rest or {}) do
		if one.state == "stuck" then
			table.insert(maybe, one)
		elseif one.state ~= "done" then
			table.insert(busy, one)
		end
	end
	local working, places = #busy, {}
	if line.rest == nil then
		for place, many in line.working do
			if place ~= "Tern" then
				table.insert(places, `{many} in {place}`)
				working += many
			end
		end
		table.sort(places)
	end

	local card: { Row } = {}
	if line.rest ~= nil and #needs + #maybe + #done + #busy > 0 then
		table.insert(card, street(needs, { maybe, busy, done }))
	elseif #needs + #maybe + working == 0 then
		table.insert(card, {
			text = if #line.unseen == 0 then "No agent is working outside Tern." else "whodo sees no agent working outside Tern.",
		})
	end
	if #line.unseen > 0 then
		table.insert(card, { text = cut(`Cannot be seen now: {table.concat(line.unseen, ", ")}`) })
	end

	local sure = math.min(#needs, AGENTS)
	local unsure = math.min(#maybe, AGENTS - sure)
	-- The finished get half of the room that is left, and what the working do not need.
	local room = AGENTS - sure - unsure
	local ended = math.min(#done, room, math.max(1, room // 2, room - #busy))
	local at = math.min(#busy, room - ended)
	for i = 1, sure do
		ask(card, needs[i], true)
	end
	for i = 1, unsure do
		ask(card, maybe[i], false)
	end
	if ended > 0 then
		local title = if (done[1].left or 0) == 0 then "Finished" elseif (done[#done].left or 0) > 0 then "Left unfinished" else "Stopped"
		table.insert(card, { id = offer(done), heading = true, text = title, actions = { { id = "seen", label = "Seen" } } })
	end
	for i = 1, ended do
		local ago, left = lasted(done[i].since), done[i].left or 0
		local when = if ago == "just now" then ago else `{ago} ago`
		table.insert(card, { label = called(done[i]), text = if left > 0 then `{when}, {left} left to do` else when })
	end
	if at > 0 then
		table.insert(card, { heading = true, text = "Working" })
	end
	for i = 1, at do
		table.insert(card, { label = called(busy[i]), text = cut(busy[i].doing or "") })
	end
	local more = count(#needs - sure, #maybe - unsure, table.move(done, ended + 1, #done, 1, {}), #busy - at)
	if #more > 0 then
		table.insert(card, { text = `More: {table.concat(more, ", ")}` })
	end
	if line.rest == nil then
		if #places > 0 then
			table.insert(card, { heading = true, text = "Working", label = cut(table.concat(places, ", ")) })
		end
		table.insert(card, { text = "To see what each does: brew upgrade whodo" })
	end
	load(card, line)

	local text = count(#needs, #maybe, done, working)[1] or ""
	if #line.unseen > 0 then
		text ..= if text == "" then "?" else " ?" -- not all is known, so this must not look like peace
	end
	return {
		text = text,
		tone = if #needs > 0 then "warn" else "muted",
		card = card,
		command = OPEN,
	}
end

local function draw()
	if now ~= nil then
		view = look(now)
		tern.chrome.refresh()
	end
end

-- Nothing to show, and why.
local function blank(card: { Row })
	now, view = nil, { text = "whodo ?", tone = "muted", card = card, command = OPEN }
	tern.chrome.refresh()
end

blank({ { text = "Starting…" } })

tern.chrome.widget("needs", {
	name = "whodo",
	description = "What your agents outside Tern do, and who needs you",
	icon = "cat",
	render = function(_pane)
		return view
	end,
})

local UPDATE: { Row } = { { text = "This whodo is too old for the plugin." }, { label = "Update it", text = "brew upgrade whodo" } }
local watch: Child? = nil
local failures = 0
-- For how many ticks nothing came.
local silent = 0
local start: () -> ()

local function failed(card: { Row })
	watch = nil
	failures += 1
	blank(card)
	-- Once more soon, then ever more rarely: whodo may be installed or updated meanwhile.
	tern.timer(math.min(600, 5 * 2 ^ math.min(failures, 7)) * 1000, start)
end

function start()
	silent = 0
	local options: SpawnOptions = {
		stdout = function(text)
			silent = 0
			local read, line = pcall(tern.json.decode, text)
			if not read or type(line) ~= "table" then
				return
			end
			if fits(line) then
				now, failures = line :: Line, 0
				draw()
			else
				blank({ { text = "This whodo needs a newer plugin." }, { text = "How to update it", href = HOME .. "/tree/main/plugins/tern" } })
			end
		end,
		exit = function(result)
			tern.log.warn("whodo --watch ended", result.status, result.stderr)
			if string.match(result.stderr, "unknown arguments") then
				failed(UPDATE)
			else
				failed({ { text = cut(string.match(result.stderr, "[^\n]+") or "whodo stopped. It starts again soon.") } })
			end
		end,
	}
	local well, child = pcall(tern.process.spawn, { "whodo", "--watch" }, options)
	if well then
		watch = child
	else
		failed({
			{ text = "whodo is not installed." },
			{ text = "brew install ahmetenesdur/tap/whodo" },
			{ text = "Other ways to install", href = HOME .. "#install" },
		})
	end
end

start()

-- "4 min" grows by itself.
local function tick()
	draw()
	silent += 1
	-- Every whodo says something at the start, and since 1.5 at least once a minute. This one hangs; `exit` starts another.
	if silent > 4 and watch ~= nil and (now == nil or now.rest ~= nil) then
		watch:kill("kill")
	end
	tern.timer(30000, tick)
end
tern.timer(30000, tick)

local function saw(done: { Agent })
	local news: { [string]: boolean? } = {}
	local line = now
	for _, one in if line ~= nil and line.rest ~= nil then line.rest else {} do
		news[one.id] = one.fresh
	end
	for id, known in seen.done do
		-- Such an old one is forgotten, unless whodo still counts it as news.
		if known.since < os.time() - 30 * DAY and not news[id] then
			seen.done[id] = nil
		end
	end
	for _, one in done do
		seen.done[one.id] = { finish = one.finish, since = one.since }
	end
	tern.kv.set("seen", seen)
	draw()
end

tern.on("widget_action", function(ev: WidgetActionEvent, cx: EffectCx)
	if ev.act == "seen" then
		saw(offers[ev.row] or {})
	else
		-- This goes to the window that was clicked. With the key of that window it would go to all that have the same one.
		cx:open(`paseo://h/{ev.act}/agent/{ev.row}`)
	end
end)

-- The window half asks whether the plugin runs on this computer, and tells when it opens whodo, which shows who finished.
tern.on("message", function(ev: HostMessage)
	if ev.data == "opened" and now ~= nil then
		saw(finished(now))
	end
	return "here"
end)

tern.on("unload", function()
	if watch ~= nil then
		watch:kill()
	end
end)
