# PoE2 Loot Helper

Desktop tool for Path of Exile 2 that knows your character and the build you follow, and answers one question
for an item you just found: *is it better than what I wear, and does it fit my build?*

<p align="center">
  <img src="docs/images/character.png" width="760" alt="Character page: equipment, jewels, skills and the stats Path of Building calculates, with warnings such as resistances below the cap">
</p>

> This product isn't affiliated with or endorsed by Grinding Gear Games in any way.
> Uses [Path of Building PoE2](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2) (MIT, © David Gowor)
> as its calculation engine, unchanged.

## Download

The files are on the [releases page](https://github.com/TFS-Tools/game-poe2-loot-helper/releases). Two versions, same
program:

| File | |
|---|---|
| **`PoE2-Loot-Helper-<version>.exe`** | Portable: one file with everything inside. It unpacks nothing. |
| `PoE2-Loot-Helper-<version>.zip` | A folder with normal files: the exe, Path of Building (`pob`) and the licences. |
| `PoE2-Loot-Helper-<version>-source.zip` | Only for developers: the source files, with Path of Building. |

- Path of Building PoE2 is included – nothing else to install.
- Your settings, your build and the look are in `%APPDATA%\PoE2 Loot Helper`, on your computer only. The data of
  the app with its old name (PoE2 Build Companion) is taken over at the first start.
- The exe is not signed: on first launch Windows shows "Windows protected your PC" → "More info" → "Run anyway".
- The app asks github.com for the latest version at start and every 6 hours. If there is a new version, it
  offers *Update and restart* in the sidebar. Only after your click it downloads the new version, checks its SHA-256
  against the one on GitHub, puts it in the place of the old one (same file name) and starts it.
- Play PoE2 in windowed or windowed fullscreen mode, so the overlay can show on top.

## How to use

The app has a **How to use** page with the steps; in short:

1. **Load your character** (*Build source*): import it in Path of Building 2 and save – the app reloads it on every
   save. Or link your public poe.ninja profile, or paste a PoB code.
2. **See where your build stands** (*Character*).
3. **Check items you find**: hover over an item in game and press **Alt+D** – better, worse or a trade-off, with
   warnings first.
4. **Find upgrades** within a budget (*Upgrades*).
5. Optional: **follow a guide** (*Target build*) and **ask an AI assistant** (*AI connection*).

<p align="center">
  <img src="docs/images/item-check.png" width="480" alt="Item check: a box beside the item card with the change of each basic stat and modifier, the worn item behind it, and a box below the card with the verdict, the damage per skill and all other changes">
  &nbsp;
  <img src="docs/images/upgrades.png" width="520" alt="Upgrades page: budget, weighting and slots, and trade listings calculated in the build">
</p>

<p align="center">
  <img src="docs/images/target-build.png" width="520" alt="Target build page: the build you follow, and per slot which target stats your gear has">
  &nbsp;
  <img src="docs/images/how-to-use.png" width="520" alt="How to use page with six steps">
</p>

<p align="center">
  <img src="docs/images/look.png" width="520" alt="Look page with the colour set Blood: colours, text size, transparency and round corners">
</p>

The screenshots use a demo build from the tests.

## Pages

The sidebar puts the everyday pages first – **Character**, **Item check**, **Upgrades**, **Target build** – then the
setup (**Build source**, **AI connection**, **Look**) and **How to use**, a step-by-step guide from loading the
character to the next upgrade. While Path of Building starts, the character page says so instead of staying empty; the build source
in use is marked.

## Basic and advanced damage

The app shows two numbers for a skill, separately:

- **Basic damage:** the hits of one projectile. No ailments, no charges, no Rage.
- **Advanced damage:** what maximum charges, Rage, ignite, poison, bleeding and all other damage add to it. Basic
  damage + advanced damage = all damage. The tooltip shows each part.

Both use the rest of the configuration in your build. The item check uses both numbers too. The AI connection gets the
advanced damage with the basic damage included.

## Look

Four colour sets, or choose each colour yourself; text size, overlay size, transparency, round corners and font. The
page writes `theme.json` in the data folder. You can also edit this file by hand; values that are missing keep their
default.

## Upgrades

On the *Upgrades* page, set a budget per item (Divine or Exalted), how much damage vs. defence counts, and the slots
to search. One click on **Find upgrades** then, per slot:

1. Path of Building weighs every mod that can roll on the slot by what it adds to your build (its own trade
   search generator).
2. Those weights become a short list of stats that matter: variants of the same stat are merged into the trade
   site's totals (single, hybrid and all-resistance mods → "total Cold Resistance"; life, mana, attributes), defence
   mods count only in the variant that works on your base (and the search stays on bases with the same defences),
   and stats worth less than 30 % of the best one are left out. The page shows what was searched for.
3. The trade site is searched **anonymously** – no login, no POESESSID, never PoB's OAuth token. A weighted search
   is too complex without login, so this is a "count" search (at least 4 of the stats with a good roll, one less
   and 70 % of the roll if that finds too little), priced up to the budget. Boots keep at least your current
   movement speed.
4. 30 listings (the cheapest ones plus a spread up to the budget) are calculated one by one in your build, exactly
   like the item check.
5. The page lists the best per slot with price, DPS, effective HP and overall gain. Items that newly drop a
   resistance below the cap, miss an attribute requirement, overdraw spirit or lose movement speed are never shown
   as upgrades.

**At least what you wear** (switch) sets each searched stat's minimum to the value on your worn item, so only items
that beat yours stat by stat are found.

Damage means your main skill's DPS. If the main skill selected in Path of Building does no damage (e.g. an aura
group), the skill with the highest DPS is used instead – for the item check too – and the page says so.

Buying stays with you: click a listing to open the trade site with that listing on top (each slot also links its
whole search). **Weighted search** opens Path of Building's own weighted search for the slot in your browser – every
mod weighted for your build, only items scoring higher than the worn one, within the budget, best first. It is too
complex for anonymous requests, but the trade site runs it when you are signed in there; the app sends nothing. Listings above the budget are left out even if the trade site lets them through – it converts
prices with its own exchange rate. The search waits for the trade site's rate
limits and stops (keeping what it found) if a limit would be exceeded. Prices are converted with poe.ninja's
exchange rates.

## AI connection (MCP, optional)

An AI assistant on the same computer (Claude Desktop, Claude Code, Codex CLI, Gemini CLI, VS Code, LM Studio … – anything
that speaks MCP) can read the build and let Path of Building calculate items. **Off by default**: turn it on under
*AI connection* ("Allow AI assistants to read my build"); while it is off, every call answers that it is off.

The page shows the entry to add to the AI program (`mcpServers` JSON and a `claude mcp add …` line) with Copy buttons.
The AI program starts the server itself: this app's exe with `--mcp`. The app does not need to be open. Local only (stdio, no network port), no login; nothing is sent to the game or the
trade site. An assistant can change only things in the app – the target build, items equipped there, the saved PoB
build in use; a running app takes such changes over right away.

| Tool | Returns |
|---|---|
| `get_character` | Class, ascendancy, level, main skill, equipped items with mods, jewels, skill gems, keystones |
| `get_stats` | Life, ES, mana, spirit, evasion, resistances, maximum hits, EHP, attributes, basic and advanced damage of the strongest skills |
| `evaluate_item` | For an item text: basic damage, advanced damage and EHP change per slot it fits, and the changed stats |
| `get_target` | The target build and, per slot, which of its stats the worn item has and which are missing |
| `set_target_build` | Sets the target build from a PoB code or a link (pobb.in, pastebin, poe.ninja, a page with a PoB code) |
| `get_skill_details` | All of PoB's numbers for one skill (hit, crit, speed, projectiles, area) and its supports |
| `get_defence_details` | Every defence and recovery number, resistances and maximum hit per element |
| `get_last_item_check` | The item last checked with the hotkey, compared with the worn gear (the app keeps it in `last-item.json` while the AI connection is on) |
| `what_if` | Extra modifiers (e.g. "+30% to Chaos Resistance") calculated as PoB custom modifiers – DPS/EHP change, build unchanged |
| `price_item` | poe.ninja price of an exchange item or unique, with the trade pair check |
| `equip_item` | Equips an item in the app's copy of the build (like "Equip in my build") |
| `list_builds` / `use_build` | Builds saved in PoB 2, and switching the app to another one |
| `search_upgrades` | The upgrade search for up to 3 slots: best listings with price, DPS/EHP change and link |

The build is the one loaded in the app – the watched PoB file is read fresh on every call, so a save in PoB is seen
right away.

## Target build

On the *Target build* page, set the build you follow – paste its Path of Building code (e.g. from a guide), use a
build saved in Path of Building 2, or paste a **link**: pobb.in, pastebin, a poe.ninja character, or a guide page that
contains a PoB code or a pobb.in link (read once, when you click). Pages behind bot checks – e.g. Mobalytics – cannot be
read automatically; copy the code from their "Path of Building" button instead. Each slot's item becomes a short list of target stats (boots: movement speed, life,
resistances …; a unique: that unique).

- **Item check:** the overlay adds "Fits your build: 3 of 4 target stats" with a checklist (✓ has, ✗ missing, your
  roll next to the guide's). Rings are compared with both target rings; for a unique target it says whether this is
  that unique.
- **Progress:** the page shows your gear against the target per slot and in total ("5 of 24 target stats").
- An item counts as soon as it has the stat – the guide's values are shown for orientation, not as a minimum.
  "+x% to all Elemental Resistances" covers a single elemental resistance. Filler stats (item rarity, light radius,
  stun threshold, on-kill effects …) are shown in grey and do not count.

## Item check

Hover over an item in game and press the hotkey (default **Alt+D**, changeable on the *Item check* page). When you
release the keys, three boxes attach to the item card of the game, in the look of the item's rarity:

- **Beside the card:** in the row of each basic stat (damage, attacks per second, armour …) the difference to the item
  you wear, and in the row of each modifier the difference to the same modifier of that item (▲ +230 Life, ▼ −420 DPS).
  Below a bar: the modifiers you lose; "lost" if they have no calculated effect. If your main skill cannot use the
  weapon, the modifiers show the DPS of the weapon itself.
  A charm slot more shows with the resistance charm for your lowest resistance.
- **Behind the small box:** the item you wear, painted like in the game. Equal modifiers are in the same row as on the
  checked item. What you lose is below, in the row of its effect. It needs enough room on the screen.
- **Above or below the card**, as wide as the card: verdict and warnings; on the left damage, effective HP, life and
  mana, on the right the DPS of each skill; below them resistances, defences and attributes.

For currency, maps and other items that you cannot wear, nothing appears.

Each box goes to the side with more free space. The boxes show only values that change:

- **Verdict:** better for your build, worse, a trade-off or about the same – from the change in basic damage and
  advanced damage of your main skill and in your effective health pool, calculated by Path of Building with the item in the slot.
- **Hard warnings first:** a resistance falls (further) below the cap, an attribute requirement is no longer met,
  spirit no longer covers your reservations. Any of these makes the verdict *Careful*.
- **Changes:** life, energy shield, mana, resistances, max physical hit, evasion, armour,
  deflection, free spirit and attributes.
- **More than one slot:** if the item fits several slots that have an item (rings, main hand and off hand, both weapon
  sets, charms, jewels), the app first asks which item to compare it with. Click the item. Weapons of the other set are
  calculated with that set.
- **Empty slot:** if you wear nothing there, both boxes show what the item adds. The small box then has the title
  "If you equip". Jewels are compared with your worn jewels; free sockets count only if you have no jewel.
- **Each modifier:** Path of Building calculates the item with and without the modifier, also for the item you wear
  (what you lose), and the DPS change of each skill. Modifiers that do not fit your character (attack or spell,
  attributes) are dimmed.
- **Equip in my build** puts the item into the local copy of your build – no new import needed. The character page
  shows "1 item changed since" with a *Reset* button; local items are applied on top of every load and kept after a
  poe.ninja refresh until poe.ninja has seen the change.
- **Find better … on the trade site** opens Path of Building's weighted search for that slot in your browser – every
  mod weighted for your build, only items scoring higher than what you wear, best first; weighting and budget as on
  the *Upgrades* page. Sign in on the trade site there; the app sends no trade request for it.

The overlay closes when you move the mouse away (you can still move onto it to click). If you prefer it to stay open
until you close it (✕), switch this on the *Item check* page. The overlay never takes the keyboard from the game.

To find the item card, the app looks at the picture of the game on the screen. It does this only while the overlay is
open, and it does not save or send the picture. The frames and the font come from the installed game. If the app does
not find the card, one box with all information appears beside the item.

## Character page

The character page is laid out like a character profile on poe.ninja:

- **Header:** league, character, level and class, account, when the build was loaded, buttons to
  copy the build code for Path of Building, paste a code or refresh.
- **Equipment** in the in-game arrangement with item pictures (read from the installed game – Steam, Epic or
  GGG's own launcher, found via the registry; without the game the item names are shown instead), weapon set I/II toggle, flasks and charms, jewels. Hovering an item shows its
  modifiers like the in-game tooltip.
- **Stats column:** character (attributes, movement speed, rarity, charges), defensive (life, ES, mana, spirit,
  armour, evasion, deflection, resistances, effective HP, max hit per damage type), recovery (regen, leech,
  ES recharge) and skills (basic and advanced damage, attack rate, crit, hit chance). Warnings for resistances
  below the cap, unmet attribute requirements and over-reserved spirit.
- **Skills** with their gems (icon from the installed game, level, quality, supports), main skill highlighted.
- **Ascendancy & keystones** with their effects and point counts.
- **Damage per skill** is calculated as if each skill were the main skill.
- **Build source:**
  - **Path of Building 2 file** (always up to date): import your character in PoB 2 (*Items and Skills*, *Passive
    Tree and Jewels*) and save with Ctrl+S. Choose the build once on the *Build source* page – the app watches the
    file and reloads it on every save. PoB keeps its own API access; the app only reads the saved file on this
    computer. The build folder is found automatically (`Documents\Path of Building (PoE2)\Builds` or the folder set
    in PoB's options).
  - **poe.ninja:** paste your character link (profile or builds page) once and click *Connect*: the
    app loads the state that poe.ninja has. *Refresh* opens your page in the browser: click "Refresh character" there
    (poe.ninja shows this button only to you, logged in), and the new state loads in the app by itself. The app asks
    only the public address of the build code. You can also load without a refresh. Requires a public profile. The app
    never sees your login.
  - **Path of Building code:** *Paste build code* reads the clipboard once, on click – works with private profiles.
- Shows how old the loaded state is and suggests refreshing after three days.

**Game rules:** one hotkey press sends exactly one copy command (Ctrl+Alt+C) to the game and reads the clipboard
once; the previous clipboard content is restored. No memory reading, no automation. The item and gem pictures are
read from the installed game's files (read-only; nothing is changed or shipped with the app, and the pictures are kept only in memory
until you close the app). Otherwise
the clipboard is only read when you click *Paste build code*. PoB's OAuth client id is
never used and no GGG API is called; the only connections to GGG are the trade searches you start on the *Upgrades*
page.

## Build from source

Needs [Rust](https://rustup.rs) and the Visual Studio C++ build tools.

```powershell
git clone https://github.com/TFS-Tools/game-poe2-loot-helper.git
cd game-poe2-loot-helper
git submodule update --init --depth 1
powershell -ExecutionPolicy Bypass -File scripts\dist.ps1
```

This makes the portable exe, the folder version and the zip with the source files in `release`. The source zip from the
releases page has Path of Building already; there, build with `cargo build --release -p loot-helper --features portable` in
`native`. For development, in `native`:

```powershell
cargo run -p loot-helper
cargo test --workspace
cargo test -p loot-helper live -- --ignored   # one real search on the trade site
```

If LuaJIT does not build, remove the environment variable `NoDefaultCurrentDirectoryInExePath` first
(`scripts\dist.ps1` does this itself). After a change to the dependencies run `python scripts\licenses.py`.

The tests never register the hotkey, never send keys and never touch your own data. With `LOOT_HELPER_SHOTS=<folder>`
the page test also saves a picture of each page.

GitHub Actions runs the tests for every push to `main` and every pull request. A tag `v<version>` (the version in
`native/Cargo.toml`) builds both versions and the source zip into a draft release, which you publish by hand.

## Layout

```
vendor/PathOfBuilding-PoE2   PoB PoE2, unchanged (git submodule)
native/base                  Data types, web requests, build codes
native/engine                Path of Building in LuaJIT on its own thread (bridge.lua), PoB build files, storage
native/logic                 Verdict, effects, target build, poe.ninja, trade search, upgrade search
native/pictures              Item and gem pictures from the installed game
native/mcp                   AI connection
native/app                   Window, overlay, hotkey, look
native/fixtures              Test data
scripts                      dist.ps1 (both versions), licenses.py
```

## License

MIT for this project's code. It is based on
[Manu-Zaser/poe2-build-companion](https://github.com/Manu-Zaser/poe2-build-companion) (MIT). Path of Building is MIT-licensed. The licences of all parts are in
[`native/app/licenses.txt`](native/app/licenses.txt), and in the app under *Licences*.
Game data contained in PoB belongs to Grinding Gear Games.