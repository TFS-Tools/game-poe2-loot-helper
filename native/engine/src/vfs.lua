-- Gives Path of Building its files from the app (packed in the exe, or a folder beside it) as if PoB's
-- src/ were the working directory. PoB cannot write anything.
local get = ...

local function norm(p)
	p = p:gsub("\\", "/"):lower()
	if p:sub(1, 3) == "../" then
		return p:sub(4)
	end
	return "src/" .. p:gsub("^%./", "")
end

local function chunk(p, name)
	local s = get(norm(p))
	if not s then
		return nil, "cannot open " .. p
	end
	return loadstring((s:gsub("^#[^\n]*", "")), "@" .. (name or p))
end

loadfile = chunk
dofile = function(p)
	local f, err = chunk(p)
	if not f then
		error(err, 0)
	end
	return f()
end

io.open = function(p, mode)
	if mode and mode:find("[wa+]") then
		return nil, p .. ": Permission denied"
	end
	local s = get(norm(p))
	if not s then
		return nil, p .. ": No such file or directory" -- PoB compares this text
	end
	local pos = 1
	local file = {}
	function file:read(f)
		if type(f) == "string" and f:find("a") then
			local r = s:sub(pos)
			pos = #s + 1
			return r
		end
		if pos > #s then
			return nil
		end
		local a, b = s:find("\r?\n", pos)
		local r = s:sub(pos, (a or #s + 1) - 1)
		pos = (b or #s) + 1
		return r
	end
	function file:lines()
		return function() return self:read("*l") end
	end
	function file:close() end
	return file
end

table.insert(package.loaders, 2, function(name)
	local path = name:gsub("%.", "/")
	for t in package.path:gmatch("[^;]+") do
		local p = t:gsub("%?", path)
		if get(norm(p)) then
			return chunk(p, name)
		end
	end
	return "\n\tno file for '" .. name .. "' in Path of Building"
end)

-- PoB only uses it for text input fields, which this app never shows.
package.preload["lua-utf8"] = function()
	return setmetatable({ next = function(_, i, d) return i + (d or 1) end }, { __index = string })
end
