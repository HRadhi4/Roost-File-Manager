# Changelog

## 0.60.0

Safer, after the review by HACS. Please update the integration too.

- **Only admins can use the file actions in Home Assistant** (copy, move, delete, rename, zip, unzip, tidy and run a rule). Before, anyone signed in to Home Assistant could call them, even without access in the App. Automations keep working. A dashboard button or a script that someone who isn't an admin starts themselves is now refused.
- The App's key shows as dots while you type it, when you connect the integration by hand and when it asks for a new key.

## 0.50.0

- **Share links through Home Assistant:** no port and no address to set up. With remote access on (like Nabu Casa) links open anywhere; without it the App tells you they open only on your home Wi-Fi. Your own address still works, and you choose in Settings. Needs the integration updated too.
- A share link that can't work yet says what is missing, instead of making a link that doesn't open.
- A link to a file that was deleted or moved says it has ended.

## 0.40.0

- The bar for selected files has the everyday buttons: Move, Copy, Rename, Delete, Share and Download. Everything you rarely need is in More, and nothing shows in both. The panel beside the files shows the file with Open, not the same buttons again.
- A ready piece you add in the code editor is always brought into view.
- French: Open, Clear, On, Off and the sleep timer say the right thing on their buttons.
- The choices under Let other devices in always stay inside their box, in every language.

## 0.30.0

- **French**: the whole app and its automations in Home Assistant, beside English, Arabic, Spanish, Russian and Chinese. It follows your phone or computer until you pick one in Settings.
- Chinese: the integration's words in Home Assistant were still in English, because Home Assistant looks for them under another name. They show now.
- On a phone, the line under a page's title goes on a second line in the longer languages, in place of being cut.
- On a phone: the name in the code editor is no longer split in the middle of a word, "Not saved yet" is under it, messages use the width of the screen, "Look and change" fits on one line, and the Windows shared folder card in Network is laid out right.

## 0.20.0

New:

- Photos, videos and music open in a small window over your files. Its full screen button gives them the whole page, and a video or song carries on where it was.
- Play on a TV or speaker: a new button on photos, videos and music shows the TVs and speakers in Home Assistant, and AirPlay or Google Cast where the browser has it. It works for files anywhere when the Roost File Manager integration is installed, and for files in Media without it.
- The list of places on the left now stays the same on every tablet and computer width.
- Press and hold works with the mouse too: on files, folders, photos, Recent, By type and servers.

Fixed:

- Back did nothing on the page for a file that isn't text. There is a Download button there now too, and Back from the code editor goes to the page you came from.
- The Next and Previous buttons on a picture jumped when pressed.
- The Sort and view window blinked with every choice, and changed its height.
- While selecting, files that aren't selected showed a ticked box. They now show an empty circle.
- The time under a file no longer breaks onto a second line.
- On a small tablet, the details panel no longer squeezes the files when one is selected, and a picture's Share button is no longer cut off.

Security. Please update.

- Searching inside files no longer follows shortcuts (links on the drive) that lead outside your folders or to a protected file. Before, a search could show a line from such a file.
- A shortcut with another name is now as protected as the file it leads to, everywhere: opening, sharing, FTP and dashboards.
- Share links: five wrong PINs stop a link even when many guesses are sent at the same moment.
- When you take away someone's access, the links they shared stop working too (for links made from this version on).
- Save from a link also refuses devices in your home that have a public IPv6 address, and stops if the drive gets full on the way.
- Downloading a whole shared folder is prepared one at a time, so a link can't fill the drive.

## 0.10.0

- Your files on a dashboard: the new Roost Files card (in Roost Cards) shows a folder, the newest camera pictures or a photo slideshow. Everyone sees only what you let them open, and protected files never show.
- Find and replace in all your files, automations, scripts and dashboards at once, for example after a device got a new name. You see every place first, and Undo brings everything back. Changes that would break a file's layout are left out.
- Clean-up helper: finds pictures nothing uses, integrations that aren't running, unused dashboard cards and old copies. You tick what goes to the bin.
- Albums: put photos from different folders together without moving them, with a slideshow.
- Share a whole folder, several files or an album with one link. People see a page with the pictures and can download one or all.
- Save from a link: paste a web address and the file goes straight into the folder. Addresses inside your own network are refused.
- Text files and tables on a server or NAS can be changed and saved back, with older versions kept and a warning when someone else changed them.
- On tablets, the buttons for selected files always fit on one line; the others are in More.
- Markdown (MD) files open as a finished page: headings, lists, tables, ticks and pictures, with a button to the code editor.
- CSV tables can be changed: tap a cell, type and save. Add rows, undo, sort by any column and find words. Sorting and finding work in Excel sheets too.
- Open a file straight from a server or NAS, or from inside a ZIP or a Home Assistant backup, without copying it out first. Folders inside archives can be opened too.
- Backups: Compare with now shows what is different, missing or new since then, line by line, and brings back single files (the file you have now goes to the bin).
- Tags: put a name and a colour on files and folders, and see everything with one tag together. Tags, favourites and recent files now follow when something is renamed or moved.
- Log viewer: errors in red, warnings in yellow, buttons to show only those, find, and new lines as they are written.
- Photos by the month they were taken, or on a map. The map is part of the App, so nothing about your photos leaves your home.
- Fixed: the Save button at the top of the code editor did nothing on phones.
- Fixed: in Arabic, file names at the top of a page were cut down to one letter, and names like "50% off" were turned around.
- Fixed: folders and files with a % sign in the name didn't open.
- CSV and TSV files open as a table, like Excel, with a button to the code editor and back.
- Text files (MD, TXT, CSV and others) open from the Documents page and from search; before, they were downloaded instead.
- Text files saved by Excel or Notepad in Arabic and other languages open too, and saving keeps them the way they were.
- Text files over 5 MB open to look at their first part, instead of downloading.

## 0.9.1

- Favourites: pressing and holding one no longer removes it straight away; it shows a remove mark on each, with Undo. Done or a tap anywhere else ends it.
- Favourite files open in their viewer instead of an empty folder.

## 0.9.0

- Photos: swipe between the pictures in a folder (or use the arrow keys), pinch or double-tap to zoom, and play a slideshow. Each photo shows when it was taken, the camera, its settings and a map link for where.
- Word, Excel and PowerPoint files open for a look, right in the App.
- Home Assistant backups show what they hold. Look inside any part and take out single files, also from backups protected with a backup key.
- Windows and NAS shared folders (SMB) in Network, next to FTP and SFTP.
- Code editor: check with Home Assistant before restarting, reload automations, scripts or all YAML after saving, try a template and see what it gives now, suggestions for each action's settings and for trigger and condition kinds, `!secret` names (a missing one is marked), tap a device to see its state, tap an `!include` to open it, and jump to any automation by name.

## 0.8.12

- One font for everything in each language (Inter, IBM Plex Sans Arabic for Arabic, the system's Chinese font for Chinese); the separate heading font is gone, which also makes the App a little smaller.
- No ··· button on every file and folder. Press and hold to select, then More in the bar holds everything else (Open, Download, Look inside, Lock, Hide, Favourites, Details…). Right-click still works on computers, and press and hold works in search results.

## 0.8.11

- The row of place buttons stays where it is when you press one further along, instead of jumping back to the start.
- Rename is in the selection bar (Move, Copy, Rename, Delete, More).
- Share buttons only show when share links are switched on in Settings.

## 0.8.10

- Storage map: eight clearly different colours, matched exactly by the dots and bars in the list below it (folders inside "Others" take its colour too).
- Long names stay on one line, cut in the middle (custom_…onents), in the map, under it and in the list.
- Grid view: tiles stay compact; one long name no longer stretches every tile. Names stay on one line, cut in the middle when long.
- The New menu's title uses the same letters as the rest of the menu.
- Opening a menu or a pop-up no longer makes the page jump.
- Code editor: no more wrong "Did you mean…" warnings. Words are only marked where Home Assistant accepts a fixed list (the top of each automation and script) and would refuse anything else; dashboards, cards and integration settings are never guessed at.

## 0.8.9

- Storage map: every part is named. Big blocks show their name and size inside; tap any block, even a tiny one, to see its name and size under the map, and tap it again to look inside.
- Very small folders are joined into one "Others" block that lists them.
- The list of folders uses the same colours as the map, so it works as the map's key. On tablets and computers it sits beside the map.

## 0.8.8

- Works like the file managers you already know: a ⋮ menu at the top right of every page holds that page's options and its help.
- "Selected" instead of "chosen". While selecting, the top shows ✕, how many are selected and Select all.
- The selection bar keeps Move, Copy, Share and Delete in the same places; the rest are under More.
- After Move or Copy, the bar says "Move here" or "Copy here".
- On a phone, Recent files come first on the Files page.
- On wide screens, your places and favourites sit in a list on the left.
- Alt+↑ goes up a folder and Enter opens the selected file.

## 0.8.7

- Smaller update: the App now carries its own small FFmpeg, built only for what the players need, instead of the full one (about 18 MB instead of about 250 MB).

## 0.8.6

- New music player: the songs of the folder play one after another, with the song's own cover, shuffle, repeat (all or one song), speed, a sleep timer (15 or 30 minutes, an hour, or the end of the song), volume and Up next. The phone's lock screen shows the song and its controls.
- New video player: controls on the picture that fade away while it plays, back and forward 10 seconds, speed, quality, subtitles (inside the video or a .srt, .vtt or .ass file beside it), picture in picture and full screen. Details of the video, and More in the same folder with pictures.
- Videos: Save a picture of this moment (saved next to the video), and Play on a TV through Home Assistant.
- New icons for the players, added to the Roost pack.

## 0.8.5

- Videos: MKV, AVI, WMV, MPEG, FLV, HEVC and older codecs now play. The App converts them while they play, with a bar that can jump anywhere and a choice of 480p, 720p or 1080p. MP4 and WebM still play directly.
- Popups: tapping outside a popup closes only the popup. It no longer also opens the file or folder underneath.
- Words in labels never break in the middle (“Document / s”). A word too wide for its tile gets slightly smaller, the same for tiles side by side.
- Long file names in headers fit in two lines, keeping the start and the ending (dashboard_backup_home-ta…-11-18.json).
- Code editor: the line under the file name shows only where the file is.
- Look inside an archive (phone): only the list moves; the Extract buttons stay at the bottom. Sizes no longer break over two lines.
- Docker: finds Home Assistant's folder and address by itself and shows the same places as the App. Places can be renamed or added, even the whole Docker server. New guide: docs/DOCKER.md.
- Docker: RFM_PUBLIC_URL is no longer needed; the address in the browser is used.
- Docker: a folder mounted straight at /files shows as one place, Files.
- Security: videos open only as real video files from this computer; a file that is secretly a playlist can't make the player read other files or reach the network.

## 0.8.4

- Phones: choosing several files works again. While choosing, a tap adds or removes a file, and each tile shows a round tick.
- Phones: the choosing bar shows the number above “chosen”, so the word no longer breaks over two lines.
- Phones and tablets: tiles can no longer be dragged by mistake (a long press chooses instead).

## 0.8.3

- One header on every page: every top button is the same size (44 px), 8 px apart and on one line, and the full screen button sits exactly on that line. Titles never wrap and push the buttons down. All Back buttons look the same.
- Storage map: a real map at the top, with every folder as a block sized by the space it takes. Tap a block to look inside.
- Files home: on tablets and computers, Storage (with a Storage map button) sits on the left and Recent on the right.
- Settings opens whole, instead of showing Look and Language first and the rest a moment later.
- Let other devices in: the address starts with ftpes:// when only encrypted connections are allowed, and a note explains that Windows File Explorer and Mac Finder can't open encrypted connections (use FileZilla or WinSCP, or switch encryption off for home use).
- Arabic, Spanish, Russian and Chinese: the Photos and Music tiles in By type were still in English. The translation check now also looks inside these lists.
- Code editor on phones: Save is a square button next to the file name, so the name has room; a name too long to fit ends in “…”.
- Code editor on phones: the line under the file name gets the full width instead of a narrow column, and the ⓘ help sits with the other tools.
- "All good" in the editor's Problems card is green, not error-coloured.
- Tablets: the side panel for a chosen file stops above the bars, so its Delete button is never covered.

## 0.8.2

- Safety: renaming or moving a folder can no longer switch off protection for what's inside it (for example renaming .storage, or a copy landing as ".storage (2)"). Such a change is refused with a plain message; ordinary renames and moves work as before.
- Safety: a share link stops at once if an admin later marks its file as protected.
- Safety: people who aren't admins can't find out that a protected file exists by asking for its details.
- Safety: copying from a network server stops if its folders lead back into themselves, instead of filling the disk.
- "Open storage settings" in the network folder guide now switches to Home Assistant's page instantly.
- Every release is now checked against the ad-blocker lists, so a new feature can't be stopped by a browser blocker again.
- Fixed: with an ad blocker in the browser, pressing a Recent item said "Can't reach Roost File Manager" and pictures could stay empty in the viewer. The blocker took one of the App's addresses for visitor tracking; it now uses a name blockers leave alone.
- While the App restarts (after an update), opening things waits for it and carries on, with a short "starting, one moment" note, instead of showing "Can't reach".

## 0.8.1

- Fixed: after an update, a page that was already open couldn't open pictures (and some other screens). It now reloads itself once and carries on; a page brought back into view also says when a new version is ready.
- Empty folders in grid view: the message and its buttons are centred across the page.
- Pictures fill wide screens, with the buttons in a column beside them, and are bigger on phones.

## 0.8.0

- Code editor: selected text now shows a clear highlight, also on the line you are on, in light and dark.
- New: "What can I do here?" (the ⓘ button) on every page explains it in a few plain lines.
- New: a one-time tip shows how to choose several files and where all the actions are. Grid tiles now have their own ··· button too.
- New: Undo after moving or copying. Moved things go back where they were; copies go to the bin.
- An empty folder now offers Upload here and New folder.
- Plainer words in Settings and Network (no more FTP or port talk up front; the technical bits are under Details for experts).
- Tablets: one tap opens a file or folder, like on a phone. Choosing one shows it in the side panel.
- New: a step-by-step guide to add a Windows shared folder or a storage box (NAS), with a button that opens Home Assistant's storage settings.
- Choices in View (sort, size, list or grid) change the folder once, without the screen flickering or redrawing several times.
- Storage map: Back goes up one folder at a time, then back to where you opened it from.
- Recent, Network, Bin and Settings have a Back button.
- The start screen, Bin, Storage map and collections show what they last had straight away and only redraw when something really changed.

## 0.7.0

- Fixed: after an update the browser could keep showing the old screens. Screen files now get new names with every version, so updates always show.
- Long names wrap at sensible places (custom_ / components) instead of splitting a word.
- No more grey square flash when tapping a button; buttons press in gently instead. The keyboard focus ring follows each button's rounded shape and shows only when using a keyboard.
- New: Let other devices in (FTP). Open your folders from Files, Finder, File Explorer or FileZilla. Off until an admin switches it on in Settings; you choose each folder (look only or look and change), protected files never show, deleted and replaced files go to the recycle bin, five wrong passwords block that device for 15 minutes, and encrypted connections (FTPS) can be required. Uses port 2121 and 30100–30104.

## 0.6.0

- Grid size: Small, Medium or Large, in View.
- The full screen button is always in the same top corner, on every screen.
- The bottom bar gives each tab the same room, so words and icons no longer feel squeezed on phones.
- Boxes side by side stay the same size in every language (for example Light, Dark and System in Arabic).
- The code editor works like VS Code and is easier: a small bar over chosen text (copy, cut, paste, select more, comment, indent), Select more (word, line, block, all), several cursors (Alt+click, Ctrl+D), move lines (Alt+↑/↓), Ctrl+/ to comment, Ctrl+L, Ctrl+G and F8.
- Problems are written on their own line in plain words, with arrows to jump between them.
- The editor checks that devices and actions exist ("There's no device called light.kitchn. Did you mean light.kitchen?") with a one-tap Fix it, shows a device's name and state when you point at it, and suggests action names as you type.
- Indentation guides and red marks for spaces left at the end of a line.
- On phones the typing keys keep the keyboard open, scroll in one row and add ← → and Select.
- A clearer Storage map: how much this folder uses next to the whole drive, what takes the space as a ranked list you can step into, and the biggest files with their usual menu. Nothing is cut off any more.
- On phones, holding a file only starts choosing; the … menu no longer pops up on top of it.
- Sizes keep their order in Arabic ("3.1 MB", not "MB 3.1").

## 0.5.0

- Home Assistant now shows the App in the store (one folder setting used an old name).
- The App's logo is the folder icon, so it reads well in dark mode too. The integration has dark-mode logos.
- The Discovered card says "Roost File Manager" instead of its code name.
- A step-by-step install guide with pictures: docs/INSTALL.md.
- The Files home starts with your folders as big tiles, each with a line saying what is in it; storage moves to the bottom.
- Clearer names: Home Assistant, Shared, Apps' files and Certificates (were Config, Share, App settings and SSL), with icons drawn for each.
- Windows stay open while you choose (View, Active links), and the page keeps your place instead of reloading.
- Top buttons with words: View, New and Upload. Two panes moved into View as Side by side.
- New: Photos, Videos, Music, Documents, Archives and Drawings from all your folders, newest first.
- New: one New button for a folder, an empty file or a server connection.
- New: Hide and show files, Lock with a password (7z, AES-256), Send to a server, and Open its folder.
- New: Swap and Between when choosing files, and "16 folders, 924 files" under each folder.
- On phones the choosing bar keeps Copy, Move and Delete in reach; everything else is under More, so nothing is cut off.
- The full screen button shows whether you are in full screen and takes you out again.
- New icons in the Roost pack, drawn the pack's way: Home Assistant files, media, shared folder, backups, app folder, certificate, network drive and sort.

## 0.4.0

- **DWG drawings in full**, with blocks, dimensions, text, layers and measuring (using GNU LibreDWG's converter, run with tight limits).
- DXF drawings now show blocks (doors, furniture, symbols), dimensions, ellipses, splines and curved lines, and skip hidden parts of dynamic blocks.
- "Fit" ignores stray objects far away from the drawing.
- **Safer and more reliable network places:** FTPS now works with a NAS's own certificate (remembered the first time, refused if it changes, like SFTP keys); SFTP connections now close after use (before, each look at a folder left one open); SFTP places with no folder start in your home folder.
- **Security:** people who aren't admins no longer see protected files anywhere (lists, search, storage map, copies, recycle bin); links and hard links inside RAR archives are never unpacked; pictures are opened within a memory limit, two at a time, and very large resizes are refused; at most 50 unfinished uploads per person; tidying a folder from an automation is admin-only.
- Updated ZIP library (fixes six published problems in the old one) and removed an unmaintained date library; GitHub now checks the libraries for known problems on every change.
- Signing in on the Docker version no longer sometimes lands back on "Please sign in".
- **More fixes from two further checks:** moving a folder to another drive no longer loses protected files inside it for people who aren't admins; "Rename many" can't rename a main place and puts every name back if something fails; copying with "replace" can't overwrite a protected file without opening it; only links that stay inside their own folder are copied; saving a file that is a link updates the real file; new names can't hide program files behind invisible direction characters; FTP data only goes to the server's own address; preferences are kept small; broken requests get a plain message.
- Arrows point the right way in Arabic; counts of 1 read properly ("1 file") in every language; a wrong archive password and other task problems are worded plainly and translated.

## 0.3.0

- **Rules that run by themselves:** tidy a folder (remove files older than a number of days, or keep only the newest), or send new files to an FTP, FTPS or SFTP server every hour, 6 hours, day or week. See what a tidy rule would remove before saving.
- **Home Assistant integration (in HACS):** found by itself when the App is installed. Actions to copy, move, delete, rename, make a folder, make or extract an archive, tidy a folder and run a rule.
- **Storage sensors:** free and used space, space used in percent, recycle bin size and items, active share links, tasks running, and the size of each folder.
- **Events for automations:** a new file in a watched folder, a finished upload, a share link download, and a rule that ran.
- **Key for automations** in Settings, for connecting by hand; it can only do everyday file work and never touches protected files.
- Safer archives and copies: protected files inside a folder are left out of new archives (unless you just opened them), and automations never copy them.
- "1 minute ago" instead of "1 minutes ago".

## 0.2.0

- **Spanish, Russian and Chinese**: the whole app in five languages. It follows your phone or computer until you pick one in Settings.
- **Storage by type**: the Home screen shows what fills the drive (pictures, videos, sounds, documents, archives, drawings, code, other files, and Home Assistant itself), each in its own colour.
- **Copy between two servers**: choose files on one FTP, FTPS or SFTP server and send them to another, or drag them across in two-pane mode. Files pass through a private folder that is emptied as soon as the copy ends.
- Copies from a server now show the right progress for whole folders.
- The Share folder is named as a folder in every language, not as the word "share".

## 0.1.0

The first release.

- **Browse** every Home Assistant folder: list on phones, grid with a side panel on tablets, picture previews, favourites, recent files and free space.
- **Upload in one tap**: choose files, take a photo or drop them in. Resumes after a dropped connection; asks once about names already there.
- **File work**: new folder, rename, rename many (date + number, numbers, add or replace words, letter case), copy, cut, paste, move, download (folders as ZIP), details, and keyboard shortcuts.
- **Recycle bin** with Undo, Restore and a chosen number of days.
- **Archives**: look inside and extract ZIP, RAR, 7z, TAR, TAR.GZ, TAR.BZ2 and GZ (all or ticked parts), and make ZIP, 7z or TAR.GZ, with passwords for ZIP and 7z. Unsafe entries are skipped and "zip bombs" are stopped.
- **Easy code editor**: colours, find and replace, undo and redo, mistakes found as you type with one-tap fixes, device suggestions, ready pieces, typing helpers, checked saving, older copies with compare.
- **Viewers**: pictures with crop and resize, SVG, sound with waveform and play on a speaker, video, PDF with find, DXF drawings with layers and measuring, DWG previews.
- **Search** by name and by words inside files, with quick filters.
- **Storage map** with the biggest files and copies of the same file.
- **Two panes** side by side on tablets, with drag and drop.
- **Network**: FTP, FTPS and SFTP servers; NAS shares from Home Assistant's Network storage.
- **Share links** for 1 hour, 1 day or 7 days, with PIN and download notifications.
- **Settings**: light, dark or system look; English and Arabic; who can use it; folders it can reach; safety; activity log; full screen.
- **Security**: only reachable through Home Assistant, per-person access, folder jail, protected files with password check, safe file types, encrypted server passwords, activity log.
