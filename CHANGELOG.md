# Changelog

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
