# Changelog

## 0.2.9

**Added**
- Updates: if there is a new version, the app offers *Update and restart* in the sidebar. After your click it downloads
  the new version, checks it, replaces the old one and starts it. The file keeps its name, so shortcuts and the AI
  connection still work. If something fails, the old version stays.

**Fixed**
- The box for a new version filled the whole sidebar. It is now only as high as its text.

## 0.2.8

**Fixed**
- Paste, copy and cut (Ctrl+V, Ctrl+C, Ctrl+X) work in all text boxes: poe.ninja link, link of the target build, budget
  and font file. Before, you could only type there.
- poe.ninja answered with error 403: the app asked an address that poe.ninja no longer allows for programs. It now uses
  only the public address of the build code. *Connect* loads the build at once; *Refresh* opens your page and loads the
  build when poe.ninja has a new state.
- Item check: modifiers of a caster, for example "increased Lightning Damage", showed as without effect. In a build from
  poe.ninja, the default attack of the weapon can be the selected main skill, and the app calculated with it. Now it
  takes your skill with the highest DPS instead.
- Item check: a modifier that does nothing for the main skill, but helps another strong skill, now shows the DPS of that
  skill. Before, it showed as "lost" or grey.
- Item check: below a narrow item, the links and the button in the bottom row no longer overlap. They become smaller with
  the box, or take two rows.

**Added**
- Item check: the worn item is now next to the small box, painted like in the game. Equal modifiers are in the same row
  as on the checked item; what you lose is below, in the row of its effect.
- Item check: if an item fits more than one filled slot (rings, main hand and off hand, both weapon sets, charms,
  jewels), the app first asks which item to compare it with. Weapons of the other set are calculated with that set.
- Item check: for an empty slot, both boxes show what the item adds ("If you equip"), now also for a jewel if your
  sockets are empty. Two empty slots of one kind are shown only once.
- Right-click menu with Cut, Copy and Paste in the text boxes for the links and the font file.

**Changed**
- Item check: the headline of the small box is now "If you switch".

## 0.2.7

**Changed**
- The app has a new name: **PoE2 Loot Helper** (before: PoE2 Build Companion). At the first start it copies your
  settings, your build and the look from the old data folder. The old folder stays and can be deleted by hand.
- The AI connection has the new name `poe2-loot-helper`: add the entry from the *AI connection* page to your AI program
  again.
- New repository: [TFS-Tools/game-poe2-loot-helper](https://github.com/TFS-Tools/game-poe2-loot-helper). The app looks
  for new versions there.
- Each release has a zip with the source files, also those of Path of Building that the app uses.
- New screenshots.

## 0.2.5

**Added**
- Item check: the small box compares the basic stats of the item with those of the worn item, each at the height of its
  row: damage of each type, critical hit chance, attacks per second, armour, evasion, energy shield, block, spirit.
- If the main skill cannot use the weapon, the box shows what each modifier adds to the DPS of the weapon itself, and a
  note says that the skill does no damage with it.
- Lost modifiers without a calculated effect are in the list too, as "lost". Life and mana regeneration are shown.

**Changed**
- Resistances and attributes are in the wide box, below the damage.

**Fixed**
- The bars are at the same places as on the item card: the app now finds them in the picture.
- The message that there is no jewel to compare with is attached to the item card.
- "You cannot use this item" was read as the name of the item.

## 0.2.4

**Changed**
- Item check: short bars in the colour of the rarity separate the parts of the small box, at the same height as on the
  item card. The long lines are gone.
- A charm slot shows as "+1 Charm slot", with the resistance charm for your lowest resistance as a hint. Before, the
  effect of a worn charm was shown.
- Jewels are compared only with the jewels in your passive tree, not with empty sockets.

**Fixed**
- The item card of the game was not found when it touches the upper edge of the screen or is beside the item.
- Rows could be at the wrong height when the card has another order than the copied text, or when the game adds two
  modifiers together.

## 0.2.3

**Changed**
- Item check: the box above or below the card shows damage, effective HP, life and mana on the left and the DPS of each
  skill on the right.
- Advanced damage is shown without the basic damage. A "+" behind the basic damage shows that you add both.
- Nothing appears for currency, maps and other items that you cannot wear.

**Fixed**
- The search for the item card of the game compares the frame at each pixel position, and also accepts a clear frame
  whose text cannot be read. The log file shows the result of each search.

## 0.2.2

**Changed**
- Item check: the box beside the item card shows all changed values. Each row shows the difference to the same modifier
  of the item you wear; the modifiers you lose are below a line. Dim lines lead from each row to the text on the card.
- The box above or below the card shows verdict, damage and warnings only.
- Character page: a two-handed weapon also shows faintly in the off hand.

**Fixed**
- A checked item was calculated with 20 % quality. The item you wear looked better than itself.
- The boxes could appear in a wrong place and cover the item card.
- The box beside the card was missing when only lost modifiers changed something.
- The keys of the copy command stay down for 100 ms, so that the game does not keep its item card open.

## 0.2.1

**New**
- The item check attaches to the item card of the game: the effect of each modifier beside the card, in the same row,
  and all other information above or below it. The boxes have the frames of the game for each rarity.

**Changed**
- The item check opens when you release the hotkey, and it never takes the keyboard from the game. Before, the item
  card of the game could stay open.
- The item check shows only values that change.

**Fixed**
- Modifiers with a possible range showed the range, not the value of the item.

## 0.2.0

The app is written again in Rust. It has the same functions, but no Electron.

**New**
- Basic and advanced damage, shown separately on the character page, in the item check and in the AI connection.
- Page *Look*: colours, text size, transparency, round corners and font. Also as a file, `theme.json`.
- *Refresh* for poe.ninja makes sure that poe.ninja has read the character again before the build loads.
- Portable exe that unpacks nothing, and a folder version with normal files.

**Changed**
- The default hotkey is Alt+D. A hotkey that you set before stays.
- The app only tells about a new version. There is no installer, and the app does not replace itself.
- Pictures of items for sale come from the installed game, not from the web.


**Removed**
- The Electron version and its build files.

## 0.1.0

- Electron version.
