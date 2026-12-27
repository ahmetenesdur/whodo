--!strict
-- Host half: runs `whodo --watch` and shows what it says in the widget bar. It only reads: whodo takes no orders here.
-- Agents in Tern are left out, since Tern itself tells about them.

type Need = { name: string, project: string, tool: string, place: string, machine: string, kind: string, since: number }
type Line = { v: number, needs: { Need }, maybe: { Need }, working: { [string]: number }, unseen: { string } }
type Row = { label: string?, text: string, tone: string?, heading: boolean? }

local OPEN = "plugin.whodo.open"
local HOME = "https://github.com/ahmetenesdur/whodo"
local TOOLS = { claude = "Claude Code", codex = "Codex", omp = "omp" }
local KINDS = { permission = "asks for permission", question = "asks a question" }

local now: Line? = nil
-- Why there is nothing to show, in words for the user.
local problem: string? = "Starting…"
local failures = 0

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

local function outside(all: { Need }): { Need }
	local found = {}
	for _, need in all do
		if need.place ~= "Tern" then
			table.insert(found, need)
		end
	end
	return found
end

-- Adds a heading with the time at its right, and a line for everyone; a card is a look, not a list to scroll.
local function add(card: { Row }, needs: { Need }, unsure: boolean)
	for i, need in needs do
		if i > 5 then
			table.insert(card, { text = `and {#needs - 5} more`, tone = "muted" })
			return
		end
		local where = if need.machine ~= "" then `{need.place} on {need.machine}` else need.place
		local what = if unsure then "may need you" else KINDS[need.kind] or "needs you"
		table.insert(card, { text = if need.name ~= "" then need.name else "A session", label = lasted(need.since), heading = true })
		table.insert(card, { text = `{TOOLS[need.tool] or need.tool} in {where} {what}`, tone = if unsure then nil else "warn" })
	end
end

local function rows(line: Line, needs: { Need }, maybe: { Need }): { Row }
	local card: { Row } = {}
	add(card, needs, false)
	add(card, maybe, true)
	if #card == 0 then
		table.insert(card, {
			text = if #line.unseen == 0 then "Nobody outside Tern needs you." else "Nobody whodo can see needs you.",
		})
	end
	local places = {}
	for place, count in line.working do
		if place ~= "Tern" then
			table.insert(places, `{count} in {place}`)
		end
	end
	table.sort(places)
	if #places > 0 then
		table.insert(card, { label = "Working", text = table.concat(places, ", "), tone = "muted" })
	end
	if #line.unseen > 0 then
		table.insert(card, { label = "Cannot be seen now", text = table.concat(line.unseen, ", "), tone = "warn" })
	end
	return card
end

tern.chrome.widget("needs", {
	name = "whodo",
	description = "Agents outside Tern that need you",
	icon = "cat",
	render = function(_pane)
		local line = now
		if line == nil then
			return { text = "whodo ?", tone = "muted", title = problem or "", command = OPEN }
		end
		local needs, maybe = outside(line.needs), outside(line.maybe)
		local text = if #needs == 1 then "1 needs you" elseif #needs > 1 then `{#needs} need you` else ""
		if text == "" and #maybe > 0 then
			text = `{#maybe} may need you`
		end
		if #line.unseen > 0 then
			text ..= if text == "" then "?" else " ?" -- not all is known, so this must not look like peace
		end
		return {
			text = text,
			tone = if #needs > 0 then "warn" elseif #maybe > 0 then nil else "muted",
			card = rows(line, needs, maybe),
			command = OPEN,
		}
	end,
})

local watch: Child? = nil
local start: () -> ()

local function failed(why: string)
	now, watch, problem = nil, nil, why
	failures += 1
	tern.chrome.refresh()
	-- Once more soon, then ever more rarely: whodo may be installed or updated meanwhile.
	tern.timer(math.min(600, 5 * 2 ^ math.min(failures, 7)) * 1000, start)
end

function start()
	local well, child = pcall(tern.process.spawn, { "whodo", "--watch" }, {
		stdout = function(text: string)
			local read, line = pcall(tern.json.decode, text)
			if read and type(line) == "table" and line.v == 1 and line.maybe then
				now, problem, failures = line :: Line, nil, 0
				tern.chrome.refresh()
			end
		end,
		exit = function(result)
			local why = string.match(result.stderr, "unknown arguments") and "Update it: brew upgrade whodo"
				or string.match(result.stderr, "[^\n]+")
				or "whodo ended"
			tern.log.warn("whodo --watch ended", result.status, result.stderr)
			failed(why)
		end,
	})
	if well then
		watch = child
	else
		failed(`whodo is not installed: {HOME}`)
	end
end

start()

-- "4 min" grows by itself.
local function tick()
	if now ~= nil and #now.needs + #now.maybe > 0 then
		tern.chrome.refresh()
	end
	tern.timer(30000, tick)
end
tick()

tern.on("unload", function()
	if watch ~= nil then
		watch:kill()
	end
end)
