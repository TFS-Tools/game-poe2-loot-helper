-- Bridge between the engine host and Path of Building PoE2 (headless).
-- Runs inside the app's LuaJIT; vfs.lua gives PoB its files as if the working directory were PoB's src/.
-- The host calls the global function __bridge(requestJson) and gets a JSON string back.
-- PoB itself stays unchanged; everything here only uses its public objects (build, itemsTab, calcsTab).

-- stdout belongs to the AI connection; everything PoB prints goes to stderr.
function print(...)
	local parts = {}
	for i = 1, select("#", ...) do
		parts[#parts + 1] = tostring((select(i, ...)))
	end
	io.stderr:write(table.concat(parts, "\t"), "\n")
end

package.path = "../runtime/lua/?.lua;../runtime/lua/?/init.lua;" .. package.path

-- PoB's Main.lua reads command-line arguments; the standalone interpreter would set this.
arg = {}

-- On a startup error HeadlessWrapper waits for Enter on stdin, which is our protocol channel.
local ioRead = io.read
io.read = function() return nil end
dofile("HeadlessWrapper.lua")
io.read = ioRead
if __mainObject__.promptMsg then
	error("PoB startup failed: " .. tostring(__mainObject__.promptMsg))
end

-- Popups cannot be seen headless; remember the last message so a failed load can report it.
local lastPopup = nil
local openMessagePopup = main.OpenMessagePopup
function main:OpenMessagePopup(title, msg)
	lastPopup = { title = tostring(title), msg = tostring(msg) }
	return openMessagePopup(self, title, msg)
end

local dkjson = require("dkjson")
local JSON_NULL = dkjson.null

local function round(v, digits)
	if type(v) ~= "number" or v ~= v or v == math.huge or v == -math.huge then
		return nil
	end
	local m = 10 ^ (digits or 1)
	return math.floor(v * m + 0.5) / m
end

-- Values shown in the overview and compared in item checks. Names are PoB output keys.
local STATS = {
	"Life", "EnergyShield", "Mana", "Spirit", "SpiritUnreserved", "Evasion", "Armour",
	"DeflectChance", "DeflectionRating", "EffectiveMovementSpeedMod",
	"TotalEHP", "PhysicalMaximumHitTaken", "FireMaximumHitTaken", "ColdMaximumHitTaken",
	"LightningMaximumHitTaken", "ChaosMaximumHitTaken",
	"CombinedDPS", "TotalDPS", "FullDPS",
	"Str", "Dex", "Int", "ReqStr", "ReqDex", "ReqInt",
	-- character / defence / recovery details for the stats column
	"EffectiveLootRarityMod", "EnduranceChargesMax", "FrenzyChargesMax", "PowerChargesMax",
	"EvadeChance", "PhysicalDamageReduction", "EffectiveBlockChance", "Ward",
	"LifeRegenRecovery", "ManaRegenRecovery", "EnergyShieldRegenRecovery",
	"LifeLeechGainRate", "ManaLeechGainRate", "EnergyShieldLeechGainRate",
	"EnergyShieldRecharge", "EnergyShieldRechargeDelay", "CharmLimit",
}

-- Per-skill values shown under "Main skills".
local SKILL_STATS = {
	"CombinedDPS", "TotalDPS", "Speed", "HitSpeed", "HitChance", "CritChance", "CritMultiplier",
	"ProjectileCount", "AreaOfEffectRadiusMetres",
}
local ELEMENTS = { "Fire", "Cold", "Lightning", "Chaos" }
for _, e in ipairs(ELEMENTS) do
	STATS[#STATS + 1] = e .. "Resist"
	STATS[#STATS + 1] = e .. "ResistTotal"
	STATS[#STATS + 1] = e .. "ResistOverCap"
	STATS[#STATS + 1] = "Missing" .. e .. "Resist"
end

local function pickStats(output)
	local res = {}
	for _, k in ipairs(STATS) do
		local v = round(output[k], 3)
		if v ~= nil then
			res[k] = v
		end
	end
	return res
end

-- PoB keeps a rolled value as a range and a position in it: "+(26-29) to Armour" → "+26 to Armour".
local function shownLine(ml)
	if ml.range and ml.line:find("%(%-?[%d%.]+%-%-?[%d%.]+%)") then
		return itemLib.applyRange(ml.line, ml.range, nil, ml.corruptedRange)
	end
	return ml.line
end

-- Item text lines as the game shows them, grouped by kind.
local function modLines(item)
	local lines = {}
	local function add(list, kind)
		for _, ml in ipairs(list or {}) do
			if ml.line and ml.line ~= "" then
				lines[#lines + 1] = { text = shownLine(ml), kind = kind, inactive = ml.modList == nil or nil }
			end
		end
	end
	add(item.enchantModLines, "enchant")
	add(item.runeModLines, "rune")
	add(item.implicitModLines, "implicit")
	add(item.explicitModLines, item.rarity == "UNIQUE" and "unique" or "explicit")
	return lines
end

-- The values on the item itself, with the names on the item card. Damage: the mean of the range.
local function properties(item)
	local res = {}
	local function add(name, v)
		if type(v) == "number" and v > 0 then
			res[name] = round(v, 2)
		end
	end
	local weapon = item.weaponData and item.weaponData[1]
	if weapon then
		for _, e in ipairs({ "Physical", "Fire", "Cold", "Lightning", "Chaos" }) do
			add(e .. " Damage", ((weapon[e .. "Min"] or 0) + (weapon[e .. "Max"] or 0)) / 2)
		end
		add("Critical Hit Chance", weapon.CritChance)
		add("Attacks per Second", weapon.AttackRate)
		add("Reload Time", weapon.ReloadTime)
	end
	local armour = item.base and item.base.armour and item.armourData
	if armour then
		add("Armour", armour.Armour)
		add("Evasion Rating", armour.Evasion)
		add("Energy Shield", armour.EnergyShield)
		add("Runic Ward", armour.Ward)
		add("Block Chance", armour.BlockChance)
	end
	add("Spirit", item.spiritValue)
	return res
end

-- The same values as rows of the item card: "Armour: 241", "Physical Damage: 12-35".
local function propertyRows(item)
	local rows = {}
	local function add(name, v, unit)
		if type(v) == "number" and v > 0 then
			rows[#rows + 1] = name .. ": " .. tostring(round(v, 2)) .. (unit or "")
		end
	end
	local weapon = item.weaponData and item.weaponData[1]
	if weapon then
		local function range(e)
			local low, high = weapon[e .. "Min"] or 0, weapon[e .. "Max"] or 0
			return high > 0 and round(low, 0) .. "-" .. round(high, 0) or nil
		end
		local elements, last = {}, nil
		for _, e in ipairs({ "Fire", "Cold", "Lightning" }) do
			if range(e) then
				elements[#elements + 1], last = range(e), e
			end
		end
		if range("Physical") then
			rows[#rows + 1] = "Physical Damage: " .. range("Physical")
		end
		if #elements > 0 then
			-- With more than one element the game has one row for all.
			rows[#rows + 1] = (#elements == 1 and last or "Elemental") .. " Damage: " .. table.concat(elements, ", ")
		end
		if range("Chaos") then
			rows[#rows + 1] = "Chaos Damage: " .. range("Chaos")
		end
		add("Critical Hit Chance", weapon.CritChance, "%")
		add("Attacks per Second", weapon.AttackRate)
		add("Reload Time", weapon.ReloadTime)
	end
	local armour = item.base and item.base.armour and item.armourData
	if armour then
		add("Block Chance", armour.BlockChance, "%")
		add("Armour", armour.Armour)
		add("Evasion Rating", armour.Evasion)
		add("Energy Shield", armour.EnergyShield)
		add("Runic Ward", armour.Ward)
	end
	add("Spirit", item.spiritValue)
	return rows
end

local function describeItem(item)
	return {
		propertyRows = propertyRows(item),
		properties = properties(item),
		name = item.name,
		title = item.title,
		base = item.baseName,
		rarity = item.rarity,
		corrupted = item.corrupted or false,
		twoHanded = item.base and item.base.tags and item.base.tags.two_hand_weapon or nil,
		quality = item.quality,
		itemLevel = item.itemLevel,
		mods = modLines(item),
		raw = item:BuildRaw(),
	}
end

-- Slots shown even when empty; other slots (charms, flasks, special slots) only when filled.
local CORE_SLOTS = {
	["Weapon 1"] = true, ["Weapon 2"] = true, Helmet = true, ["Body Armour"] = true, Gloves = true,
	Boots = true, Amulet = true, ["Ring 1"] = true, ["Ring 2"] = true, Belt = true,
}

local function isJewelSlot(slotName)
	return slotName:find("^Jewel") or slotName:find("Socket") ~= nil
end

-- Equipped items in PoB's slot order: both weapon sets (set = 1 or 2), other visible slots, jewels.
local function equipped()
	local itemsTab = build.itemsTab
	local gear, jewels = {}, {}
	for _, slot in ipairs(itemsTab.orderedSlots) do
		local name = slot.slotName
		local item = itemsTab.items[slot.selItemId]
		if isJewelSlot(name) then
			if item then
				jewels[#jewels + 1] = { slot = name, item = describeItem(item) }
			end
		elseif (slot.weaponSet or not slot.shown or slot.shown()) and (item or CORE_SLOTS[name:gsub(" Swap$", "")]) then
			gear[#gear + 1] = { slot = name, set = slot.weaponSet or JSON_NULL, item = item and describeItem(item) or JSON_NULL }
		end
	end
	return gear, jewels
end

-- PoB keeps the effect of radius jewels until a jewel changes, but the first passive it calculates after
-- that still gets the old one. So the kept effects are dropped before every calculation.
local function dropJewelCache()
	GlobalCache.cachedData.CALCULATOR.radiusJewelData = nil
end

-- PoB's calculator for "what if" questions, and the numbers of the build as it is.
local function calculator()
	dropJewelCache()
	local calcFunc, base = build.calcsTab:GetMiscCalculator()
	return function(...)
		dropJewelCache()
		return calcFunc(...)
	end, base
end

-- DPS of every enabled skill group, each calculated as if it were the main skill – the same number
-- PoB shows when that skill is selected. Uses PoB's calculator overrides, so the build is unchanged.
local function skillDps(override)
	local calcFunc = calculator()
	local res = {}
	for i, group in ipairs(build.skillsTab.socketGroupList) do
		local skills = group.displaySkillList
		if group.enabled ~= false and skills and #skills > 0 then
			local active = skills[group.mainActiveSkill or 1] or skills[1]
			local ok, out = pcall(calcFunc, {
				mainSocketGroup = i,
				weaponSet = group.usingSkillSet,
				repSlotName = override and override.repSlotName,
				repItem = override and override.repItem,
			})
			local dps = ok and out and (out.CombinedDPS or out.TotalDPS) or 0
			if dps >= 1 and active.activeEffect and active.activeEffect.grantedEffect then
				local stats = {}
				for _, k in ipairs(SKILL_STATS) do
					stats[k] = round(out[k], 2)
				end
				res[#res + 1] = {
					group = i,
					name = active.activeEffect.grantedEffect.name,
					part = active.skillPartName,
					dps = round(dps, 1),
					stats = stats,
					main = i == build.mainSocketGroup or nil,
				}
			end
		end
	end
	table.sort(res, function(a, b) return a.dps > b.dps end)
	return res
end

-- ---------- Basic and advanced damage ----------
-- basic:    hits of one projectile; no ailments, no charges, no Rage.
-- advanced: maximum charges and Rage; hits, ailments and the other damage PoB lists, all together.
-- Everything else (enemy, conditions, buffs) stays as it is set in the build.

local CHARGES = { "Power", "Frenzy", "Endurance" }

-- Runs fn with the charge and Rage options of one reading, then restores the options of the build.
local function withReading(advanced, fn)
	local configTab = build.configTab
	local set = configTab.configSets[configTab.activeConfigSetId]
	local saved = {}
	local function option(name, value)
		saved[name] = { set.input[name], set.placeholder[name] }
		set.input[name], set.placeholder[name] = value, nil
	end
	for _, charge in ipairs(CHARGES) do
		option("use" .. charge .. "Charges", advanced or nil)
		option("override" .. charge .. "Charges", nil)
	end
	option("multiplierRage", advanced and 1000 or nil) -- PoB limits it to the maximum
	configTab:BuildModList()
	local ok, res = pcall(fn)
	for name, old in pairs(saved) do
		set.input[name], set.placeholder[name] = old[1], old[2]
	end
	configTab:BuildModList()
	if not ok then
		error(res, 0)
	end
	return res
end

-- Damage of the hits alone. PoB's combined number is made of the hits, Impale, damage over time and Culling.
local function hitDamage(out)
	local combined = (out.CombinedDPS or 0) / (out.CullMultiplier or 1) / (out.ReservationDpsMultiplier or 1) - (out.ImpaleDPS or 0)
	local dps, average = out.TotalDPS or 0, out.AverageDamage or 0
	-- Skills with a cooldown show the damage of one use instead of DPS.
	return math.abs(combined - (out.TotalDotDPS or 0) - dps) <= math.abs(combined - average) and dps or average
end

local function damage(basic, out)
	local hit = hitDamage(out)
	local parts = {}
	local function part(name, dps)
		if dps and dps >= 1 then
			parts[#parts + 1] = { name = name, dps = round(dps, 1) }
		end
	end
	part("Hits", hit)
	if hit == (out.TotalDPS or 0) then -- PoB does not add damage over time to the damage of one use
		part("Ignite", out.TotalIgniteDPS or out.IgniteDPS)
		part("Bleed", out.TotalBleedDPS or out.BleedDPS)
		part("Poison", out.TotalPoisonDPS or out.PoisonDPS)
		part("Damage over time", (out.TotalDot or 0) + (out.DecayDPS or 0))
		part("Ground effects", (out.CausticGroundDPS or 0) + (out.BurningGroundDPS or 0))
	end
	part("Impale", out.ImpaleDPS)
	part("Culling Strike", out.CullingDPS)
	table.sort(parts, function(a, b) return a.dps > b.dps end)
	local projectiles = math.floor(out.ProjectileCount or 1)
	local advanced = out.CombinedDPS or 0
	return {
		basic = round(hitDamage(basic), 1) or 0,
		advanced = round(advanced, 1) or 0,
		parts = parts,
		projectiles = projectiles > 1 and projectiles or nil,
		allProjectiles = projectiles > 1 and round(advanced + hit * (projectiles - 1), 1) or nil,
	}
end

-- Both readings for a list of calculator overrides.
local function damages(overrides)
	local calcFunc = calculator()
	local function all()
		local res = {}
		for i, override in ipairs(overrides) do
			res[i] = calcFunc(override, false, nil, true)
		end
		return res
	end
	local basic, advanced = withReading(false, all), withReading(true, all)
	local res = {}
	for i in ipairs(overrides) do
		res[i] = damage(basic[i], advanced[i])
	end
	return res
end

local DAMAGE_SKILLS = 5

-- Adds both readings to the first skills of a skillDps() list.
local function addDamages(skills)
	local overrides = {}
	for i = 1, math.min(DAMAGE_SKILLS, #skills) do
		local group = build.skillsTab.socketGroupList[skills[i].group]
		overrides[i] = { mainSocketGroup = skills[i].group, weaponSet = group.usingSkillSet }
	end
	local ok, res = pcall(damages, overrides)
	for i in ipairs(ok and res or {}) do
		skills[i].damage = res[i]
	end
	return skills
end

-- Skill groups with their gems, as in PoB's Skills tab.
local function gemGroups()
	local res = {}
	for i, group in ipairs(build.skillsTab.socketGroupList) do
		local gems = {}
		for _, gem in ipairs(group.gemList or {}) do
			local granted = gem.gemData and gem.gemData.grantedEffect
			local effect = granted or gem.grantedEffect -- skills from items have no gem
			gems[#gems + 1] = {
				name = gem.nameSpec ~= "" and gem.nameSpec or (granted and granted.name) or "?",
				level = gem.level,
				quality = gem.quality,
				support = granted and granted.support or false,
				enabled = gem.enabled ~= false,
				gemId = gem.gemData and gem.gemData.gameId,
				effectId = effect and effect.id,
			}
		end
		if #gems > 0 then
			res[#res + 1] = {
				index = i,
				label = group.label ~= "" and group.label or JSON_NULL,
				slot = group.slot or JSON_NULL,
				fromItem = group.source ~= nil or nil,
				enabled = group.enabled ~= false,
				main = i == build.mainSocketGroup or nil,
				gems = gems,
			}
		end
	end
	return res
end

-- Allocated keystones and ascendancy nodes, plus point counts as PoB counts them.
local function passives()
	local spec = build.spec
	if not spec then
		return { points = 0, weaponSetPoints = 0, ascendancyPoints = 0, nodes = {} }
	end
	local nodes = {}
	for _, node in pairs(spec.allocNodes) do
		local kind = node.ascendancyName and not node.isAscendancyStart and (node.type == "Notable" or node.isNotable) and "ascendancy"
			or (not node.ascendancyName and node.type == "Keystone" and "keystone")
		if kind then
			nodes[#nodes + 1] = { name = node.dn, kind = kind, lines = node.sd or {} }
		end
	end
	table.sort(nodes, function(a, b)
		if a.kind ~= b.kind then return a.kind == "ascendancy" end
		return a.name < b.name
	end)
	local used, ascUsed, _, _, ws1, ws2 = spec:CountAllocNodes()
	-- Weapon set points are spent twice (once per set) but count once, as in game.
	return { points = used - ws1 - ws2 + math.max(ws1, ws2), weaponSetPoints = math.max(ws1, ws2), ascendancyPoints = ascUsed, nodes = nodes }
end

-- true when ensureMainSkill (below) had to pick the main skill.
local mainSkillAuto = false

local function mainSkillName()
	local env = build.calcsTab.mainEnv
	local skill = env and env.player and env.player.mainSkill
	if skill and skill.activeEffect and skill.activeEffect.grantedEffect then
		return skill.activeEffect.grantedEffect.name
	end
end

-- The attack that comes with every weapon, not improved by the player (PoB leaves it out of the full DPS as well).
local function plainAttack(group)
	return group.source == "Default Attack" and #(group.gemList or {}) <= 1 and not group.includeInFullDPS
end

-- The other skills that count for the character: at least a tenth of the DPS of the best one. For modifiers
-- that do nothing for the main skill.
local otherSkills = {}
local OTHER_SKILLS = 3

local function findOtherSkills(skills)
	otherSkills = {}
	local best
	for _, s in ipairs(skills) do
		local group = build.skillsTab.socketGroupList[s.group]
		if not plainAttack(group) then
			best = best or s.dps
			if not s.main and #otherSkills < OTHER_SKILLS and s.dps >= best * 0.1 then
				otherSkills[#otherSkills + 1] = { name = s.name, group = s.group, weaponSet = group.usingSkillSet }
			end
		end
	end
end

local function overview()
	local gear, jewels = equipped()
	local skills = skillDps()
	findOtherSkills(skills)
	return {
		className = build.spec and build.spec.curClassName,
		ascendancy = build.spec and build.spec.curAscendClassName,
		level = build.characterLevel,
		mainSkill = mainSkillName(),
		mainSkillAuto = mainSkillAuto or nil,
		weaponSet = build.calcsTab.mainEnv and build.calcsTab.mainEnv.weaponSet or 1,
		stats = pickStats(build.calcsTab.mainOutput),
		skills = addDamages(skills),
		gemGroups = gemGroups(),
		passives = passives(),
		gear = gear,
		jewels = jewels,
	}
end

local handlers = {}

-- Item from text copied in game (or PoB's own item text). Errors if PoB does not know the base.
local function parseItem(text)
	local item = new("Item"):Item(text)
	if not item.base then
		error("Path of Building does not know this item base", 0)
	end
	-- No NormaliseQuality here: it would give every item 20 % quality, and the same item would look better than the worn one.
	item:BuildModList()
	return item
end

-- Puts items into slots of the loaded build, like equipping them in PoB, and recalculates.
-- Returns one result per entry: { ok = true } or { error = "..." }.
local function applyEquips(equips)
	local itemsTab = build.itemsTab
	local results = {}
	for i, e in ipairs(equips or {}) do
		local ok, err = pcall(function()
			local slot = itemsTab.slots[e.slot]
			if not slot then
				error("unknown slot " .. tostring(e.slot), 0)
			end
			local item = parseItem(e.itemText)
			if not itemsTab:IsItemValidForSlot(item, e.slot) then
				error("this item does not fit into " .. e.slot, 0)
			end
			itemsTab:AddItem(item, true)
			slot:SetSelItemId(item.id)
		end)
		results[i] = ok and { ok = true } or { error = tostring(err) }
	end
	if #results > 0 then
		itemsTab:PopulateSlots()
		build.buildFlag = true
		runCallback("OnFrame")
	end
	return results
end

-- The skill group with the highest DPS becomes the main skill – in this copy only – if the one selected in PoB
-- * does no damage (e.g. a buff or aura group): all DPS changes would be 0;
-- * has no skill: PoB then calculates a punch;
-- * is the plain default attack of the weapon. Codes from poe.ninja can have this group
--   selected: a caster would be judged by the hits of the staff.
local function ensureMainSkill()
	mainSkillAuto = false
	local out = build.calcsTab.mainOutput
	local group = build.skillsTab.socketGroupList[build.mainSocketGroup]
	local usable = group and group.enabled ~= false and #(group.displaySkillList or {}) > 0 and not plainAttack(group)
	if not out or usable and ((out.CombinedDPS or 0) >= 1 or (out.TotalDPS or 0) >= 1) then
		return
	end
	local skills = skillDps()
	local best = skills[1]
	for _, s in ipairs(skills) do
		if not plainAttack(build.skillsTab.socketGroupList[s.group]) then
			best = s
			break
		end
	end
	if not best or best.group == build.mainSocketGroup then
		return
	end
	build.mainSocketGroup = best.group
	build.buildFlag = true
	runCallback("OnFrame")
	mainSkillAuto = true
end

function handlers.load(req)
	lastPopup = nil
	loadBuildFromXML(req.xml, req.name or "")
	if not build.calcsTab.mainOutput then
		-- PoB reports some load failures only in a popup (for example an unknown passive tree version).
		if lastPopup then
			error(lastPopup.title .. ": " .. lastPopup.msg:gsub("\n", " "), 0)
		end
		error("The build could not be calculated")
	end
	local equips = applyEquips(req.equips)
	ensureMainSkill()
	local res = overview()
	res.equips = #equips > 0 and equips or JSON_NULL
	return res
end

function handlers.overview()
	return overview()
end

-- Equips one item in the loaded build ("Equip in my build").
function handlers.equip(req)
	local r = applyEquips({ { slot = req.slot, itemText = req.itemText } })[1]
	if r.error then
		error(r.error, 0)
	end
	return overview()
end

local function activeWeaponSet()
	return build.calcsTab.mainEnv and build.calcsTab.mainEnv.weaponSet or 1
end

-- What the calculator needs for a slot of the weapon set that is not active: that set, with the main skill, or
-- with the best skill of that set if the main skill belongs to the other one. Also returns the skill.
local function contextOf(slot)
	local function skillOf(index)
		local group = build.skillsTab.socketGroupList[index]
		local skills = group and group.displaySkillList or {}
		return skills[group and group.mainActiveSkill or 1] or skills[1]
	end
	local set = slot.weaponSet
	if not set or set == activeWeaponSet() then
		return {}, build.calcsTab.mainEnv and build.calcsTab.mainEnv.player.mainSkill
	end
	local index = build.mainSocketGroup
	local group = build.skillsTab.socketGroupList[index]
	if not group or group["set" .. set] == false then
		for _, s in ipairs(skillDps()) do
			local g = build.skillsTab.socketGroupList[s.group]
			if g["set" .. set] ~= false then
				index = s.group
				if not plainAttack(g) then
					break
				end
			end
		end
	end
	return { weaponSet = set, mainSocketGroup = index }, skillOf(index)
end

local function with(context, more)
	for k, v in pairs(context) do
		more[k] = v
	end
	return more
end

-- Can this item go into this slot now?
local function fits(item, slotName, slot)
	local itemsTab = build.itemsTab
	-- Of the jewel sockets only those of the passive tree with a jewel in them; without any jewel the free ones.
	local inUse = not isJewelSlot(slotName)
	if not inUse then
		local allocated = slot.nodeId and build.spec.allocNodes[slot.nodeId] ~= nil
		if itemsTab.items[slot.selItemId] then
			inUse = allocated or not slot.nodeId
		elseif allocated then
			inUse = true
			for name, other in pairs(itemsTab.slots) do
				if isJewelSlot(name) and itemsTab.items[other.selItemId] and (not other.nodeId or build.spec.allocNodes[other.nodeId])
					and itemsTab:IsItemValidForSlot(item, name) then
					inUse = false
				end
			end
		end
	end
	return itemsTab:IsItemValidForSlot(item, slotName) and not slot.inactive and inUse
		and (slot.weaponSet or not slot.shown or slot.shown())
end

-- The slots of both weapon sets that an item fits: the filled ones with the worn item, and the names of the empty ones.
function handlers.slots(req)
	local item = parseItem(req.itemText)
	local itemsTab = build.itemsTab
	local res, empty = {}, {}
	for _, slot in ipairs(itemsTab.orderedSlots) do
		local worn = itemsTab.items[slot.selItemId]
		if fits(item, slot.slotName, slot) then
			if worn then
				res[#res + 1] = { slot = slot.slotName, item = describeItem(worn) }
			else
				empty[#empty + 1] = slot.slotName
			end
		end
	end
	return { item = describeItem(item), slots = res, empty = empty }
end

-- Compares an item (game copy text) against what is equipped: in one slot, or in every slot it fits.
function handlers.compare(req)
	local item = parseItem(req.itemText)

	local itemsTab = build.itemsTab
	local calcFunc, base = calculator()
	local weaponSet = activeWeaponSet()
	local context, skill = {}, nil
	if req.slot then
		local slot = itemsTab.slots[req.slot]
		if not slot then
			error("unknown slot " .. tostring(req.slot), 0)
		end
		context, skill = contextOf(slot)
		if context.weaponSet then
			base = calcFunc(with(context, {}))
		end
	end
	local before = pickStats(base)
	local results, overrides = {}, {}
	for slotName, slot in pairs(itemsTab.slots) do
		if fits(item, slotName, slot) and (req.slot and slotName == req.slot or not req.slot and (not slot.weaponSet or slot.weaponSet == weaponSet)) then
			local current = itemsTab.items[slot.selItemId]
			local after = pickStats(calcFunc(with(context, { repSlotName = slotName, repItem = item }), req.fullDps))
			local delta = {}
			for k, v in pairs(after) do
				if before[k] and v ~= before[k] then
					delta[k] = round(v - before[k], 1)
				end
			end
			results[#results + 1] = {
				slot = slotName,
				replaces = current and current.name or JSON_NULL,
				worn = current and properties(current) or nil,
				after = after,
				delta = delta,
			}
			overrides[#overrides + 1] = with(context, { repSlotName = slotName, repItem = item })
		end
	end
	-- Basic and advanced damage: the build as it is, then with the item in each slot.
	overrides[#overrides + 1] = with(context, {})
	local ok, both = pcall(damages, overrides)
	for i, r in ipairs(results) do
		r.damage = ok and both[i] or nil
	end
	local effect = skill and skill.activeEffect and skill.activeEffect.grantedEffect
	return { item = describeItem(item), slots = results, before = before, mainSkill = effect and effect.name or nil, damage = ok and both[#overrides] or nil }
end

-- What each mod of an item does: the character's numbers with the item, and again without each of its
-- mods (PoB's own switch for a single mod line). side "gained" = the checked item, "lost" = the worn one.
-- The build itself is never modified.
function handlers.effects(req)
	local itemsTab = build.itemsTab
	local slot = itemsTab.slots[req.slot]
	if not slot then
		error("unknown slot " .. tostring(req.slot), 0)
	end
	local context, mainSkill = contextOf(slot)
	local types = mainSkill and mainSkill.skillTypes or {}
	local res = {
		full = {},
		mods = {},
		skill = {
			attack = types[SkillType.Attack] or false,
			spell = types[SkillType.Spell] or false,
			minion = mainSkill and mainSkill.minion ~= nil or false,
		},
	}
	local current = itemsTab.items[slot.selItemId]
	local text = req.side == "lost" and (current and current:BuildRaw()) or req.side ~= "lost" and req.itemText
	if not text then
		return res -- the slot is empty
	end
	local item = parseItem(text)
	local calcFunc = calculator()
	local raw = item.raw
	local function calc()
		local stats = pickStats(calcFunc(with(context, { repSlotName = req.slot, repItem = item })))
		-- For a weapon that the main skill cannot use.
		local weapon = item.weaponData and item.weaponData[1]
		stats.WeaponDPS = weapon and round(weapon.TotalDPS, 2) or nil
		return stats
	end
	res.full = calc()
	local function otherDps(skill)
		local ok, out = pcall(calcFunc, { mainSocketGroup = skill.group, weaponSet = skill.weaponSet, repSlotName = req.slot, repItem = item })
		return ok and out and round(out.CombinedDPS or out.TotalDPS, 3) or 0
	end
	local others = {}
	for i, skill in ipairs(otherSkills) do
		others[i] = otherDps(skill)
	end
	-- Nothing changes for the main skill and the character.
	local function noEffect(without)
		for _, stats in ipairs({ res.full, without }) do
			for k in pairs(stats) do
				if k ~= "WeaponDPS" and k ~= "TotalDPS" and k ~= "FullDPS" then
					local limit = k == "CombinedDPS" and math.max(1, (res.full[k] or 0) * 0.0005) or 0.01
					if math.abs((res.full[k] or 0) - (without[k] or 0)) >= limit then
						return false
					end
				end
			end
		end
		return true
	end
	-- The other skill that changes most without the modifier.
	local function otherEffect()
		local best, share = nil, 0
		for i, skill in ipairs(otherSkills) do
			local without = otherDps(skill)
			local change = math.abs(others[i] - without) / math.max(others[i], without, 1)
			if change > share then
				best, share = { name = skill.name, full = others[i], without = without }, change
			end
		end
		return best
	end
	local function each(list, kind)
		for _, ml in ipairs(list or {}) do
			if ml.line and ml.line ~= "" then
				local entry = { text = shownLine(ml), kind = kind, inactive = (ml.modList == nil or ml.extra ~= nil) or nil, without = res.full }
				if not entry.inactive and not ml.disabled then
					-- "extra" as well: PoB still adds an item's bonus to socketed runes for a line that is only disabled.
					ml.disabled, ml.extra = true, "off"
					item.raw = raw .. "\n" .. #res.mods -- PoB tells radius jewels apart by their text
					item:BuildModList()
					entry.without = calc()
					if noEffect(entry.without) then
						entry.other = otherEffect()
					end
					ml.disabled, ml.extra = nil, nil
				end
				res.mods[#res.mods + 1] = entry
			end
		end
	end
	each(item.enchantModLines, "enchant")
	each(item.runeModLines, "rune")
	each(item.implicitModLines, "implicit")
	each(item.explicitModLines, item.rarity == "UNIQUE" and "unique" or "explicit")
	return res
end

-- DPS of every damage skill with the item in the slot, each as if it were the main skill.
function handlers.skillEffects(req)
	local item = parseItem(req.itemText)
	local before = skillDps()
	local after = {}
	for _, s in ipairs(skillDps({ repSlotName = req.slot, repItem = item })) do
		after[s.group] = s.dps
	end
	local res = {}
	for i, s in ipairs(before) do
		if i > 6 then
			break
		end
		res[i] = { name = s.part and (s.name .. " (" .. s.part .. ")") or s.name, before = s.dps, after = after[s.group] or 0 }
	end
	return { skills = res }
end

-- "What if": adds mod lines as PoB custom modifiers (like PoB's Config tab), recalculates, removes them
-- again. The build itself stays as it was. Lines PoB does not understand are returned, not applied.
function handlers.whatIf(req)
	local configTab = build.configTab
	local set = configTab.configSets[configTab.activeConfigSetId]
	set.customModsList = set.customModsList or {}
	local lines, unknown = {}, {}
	for _, line in ipairs(req.mods or {}) do
		local stripped = tostring(line):match("^%s*(.-)%s*$")
		if stripped ~= "" then
			local mods, extra = modLib.parseMod(stripped)
			if mods and #mods > 0 and not extra then
				lines[#lines + 1] = stripped
			else
				unknown[#unknown + 1] = stripped
			end
		end
	end
	local before = pickStats(build.calcsTab.mainOutput)
	local after = before
	if #lines > 0 then
		local block = { title = "Loot Helper what-if", enabled = true, text = table.concat(lines, "\n") }
		table.insert(set.customModsList, block)
		local ok, err = pcall(function()
			configTab:BuildModList()
			build.buildFlag = true
			runCallback("OnFrame")
			after = pickStats(build.calcsTab.mainOutput)
		end)
		for i = #set.customModsList, 1, -1 do
			if set.customModsList[i] == block then
				table.remove(set.customModsList, i)
			end
		end
		configTab:BuildModList()
		build.buildFlag = true
		runCallback("OnFrame")
		if not ok then
			error(err, 0)
		end
	end
	return { applied = lines, unknown = unknown, before = before, after = after }
end

-- Upgrade search, step 2: puts each candidate (PoB item text built from a trade listing) into ONE slot
-- and recalculates. The build itself is never modified. A candidate that fails to parse or does not fit
-- the slot gets an error instead of numbers.
function handlers.evaluate(req)
	local itemsTab = build.itemsTab
	local slot = itemsTab.slots[req.slot]
	if not slot then
		error("unknown slot " .. tostring(req.slot), 0)
	end
	local calcFunc, base = calculator()
	local current = itemsTab.items[slot.selItemId]
	local results = {}
	for _, entry in ipairs(req.items or {}) do
		local ok, res = pcall(function()
			local item = parseItem(entry.itemText)
			if not itemsTab:IsItemValidForSlot(item, req.slot) then
				error("does not fit " .. req.slot, 0)
			end
			return { key = entry.key, item = describeItem(item), after = pickStats(calcFunc({ repSlotName = req.slot, repItem = item }, req.fullDps)) }
		end)
		results[#results + 1] = ok and res or { key = entry.key, error = tostring(res) }
	end
	return { slot = req.slot, replaces = current and current.name or JSON_NULL, before = pickStats(base), results = results }
end

-- Upgrade search, step 1: PoB's own weighted trade query for one slot (TradeQueryGenerator), run
-- headless. PoB tests every mod that can roll on the slot's item category against the build and turns
-- the gain in DPS / effective HP into weights; the price limit becomes a trade price filter.
-- Only the query is built here – PoB's own trade requests (and its OAuth token) are never used.
function handlers.upgradeQuery(req)
	local slot = build.itemsTab.slots[req.slot]
	if not slot then
		error("unknown slot " .. tostring(req.slot), 0)
	end
	local gen = new("TradeQueryGenerator"):TradeQueryGenerator({ itemsTab = build.itemsTab })
	-- 1 = instant buyout only ("securable"), 2 = instant buyout and in person ("available")
	gen.tradeTypeIndex = req.instantOnly == false and 2 or 1
	local result
	gen.requesterCallback = function(_, query, err)
		result = { query = query, error = err }
	end
	gen.requesterContext = {}
	gen:StartQuery(slot, {
		statWeights = {
			-- The main skill's DPS, as the item check and the ranking use it (PoB's "FullDPS" only counts
			-- skills ticked "Include in Full DPS", which many builds have none of).
			{ stat = "CombinedDPS", weightMult = req.dpsWeight or 1.0 },
			{ stat = "TotalEHP", weightMult = req.ehpWeight or 0.5 },
		},
		maxPrice = req.maxPrice,
		maxPriceType = req.maxPriceType,
		includeCorrupted = req.includeCorrupted == true,
		includeRunes = false,
		includeMirrored = false,
	})
	if not gen.calcContext.co then
		error("this slot is not supported by the upgrade search", 0)
	end
	-- PoB normally advances the calculation once per frame; headless we simply run it to the end.
	while gen.calcContext.co do
		gen:OnFrame()
	end
	if not result then
		error("the upgrade search produced no query", 0)
	end
	if result.error then
		error(result.error, 0)
	end
	-- PoB sorted modWeights by their effect (meanStatDiff), most valuable first. weight = effect per point,
	-- so effect / weight = the roll PoB tested (midpoint of the mod's range on this item category).
	-- Trade stat id → its text ("#% to Cold Resistance"), to group mods that are alternatives.
	local texts = {}
	for _, list in pairs(gen.modData or {}) do
		for _, entry in pairs(list) do
			if entry.tradeMod and entry.tradeMod.id then
				texts[entry.tradeMod.id] = entry.tradeMod.text
			end
		end
	end
	local mods = {}
	for i, m in ipairs(gen.modWeights) do
		if i > 30 then
			break
		end
		mods[i] = {
			id = m.tradeModId,
			text = texts[m.tradeModId] or JSON_NULL,
			weight = m.weight,
			effect = m.meanStatDiff,
			testedValue = m.weight ~= 0 and round(m.meanStatDiff / m.weight, 2) or JSON_NULL,
		}
	end
	-- Defences of the worn base: local "% increased Evasion" etc. only work on a base that has them.
	local existing = build.itemsTab.items[slot.selItemId]
	local armour = existing and existing.base and existing.base.armour
	return {
		query = { query = result.query, sort = { ["statgroup.0"] = "desc" } },
		mods = mods,
		base = existing and existing.baseName or JSON_NULL,
		defences = armour and {
			armour = armour.Armour ~= nil,
			evasion = armour.Evasion ~= nil,
			energyShield = armour.EnergyShield ~= nil,
		} or JSON_NULL,
	}
end

function __bridge(requestJson)
	local req = dkjson.decode(requestJson)
	local handler = req and handlers[req.cmd]
	if not handler then
		return dkjson.encode({ error = "unknown command " .. tostring(req and req.cmd) })
	end
	local ok, res = pcall(handler, req)
	if not ok then
		return dkjson.encode({ error = tostring(res) })
	end
	return dkjson.encode(res)
end
