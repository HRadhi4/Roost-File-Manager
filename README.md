<p align="center"><img src="docs/icon.png" width="96" alt=""></p>

<h1 align="center">Roost File Manager</h1>

<p align="center"><b>Every file in your home, one tap away. Upload, open, edit and share, with nothing to learn.</b><br>
A file manager for Home Assistant that feels like the one on your phone · photos, videos, music, archives and YAML · your NAS and FTP · safe by default</p>

<p align="center">
<a href="https://hacs.xyz"><img src="https://img.shields.io/badge/HACS-Custom-41BDF5.svg" alt="HACS"></a>
<a href="https://github.com/HRadhi4/Roost-File-Manager/releases/latest"><img src="https://img.shields.io/github/v/release/HRadhi4/Roost-File-Manager?color=6D4BFF" alt="Release"></a>
<a href="https://github.com/HRadhi4/Roost-File-Manager/actions/workflows/validate.yml"><img src="https://github.com/HRadhi4/Roost-File-Manager/actions/workflows/validate.yml/badge.svg" alt="Validate"></a>
<a href="LICENSE"><img src="https://img.shields.io/github/license/HRadhi4/Roost-File-Manager?color=2BC4A8" alt="License"></a>
<a href="https://ko-fi.com/hradhi4"><img src="https://img.shields.io/badge/Ko--fi-Buy%20me%20a%20coffee-FF5E5B?logo=kofi&logoColor=white" alt="Support on Ko-fi"></a>
</p>

<p align="center">
<a href="https://my.home-assistant.io/redirect/supervisor_add_addon_repository/?repository_url=https%3A%2F%2Fgithub.com%2FHRadhi4%2FRoost-File-Manager"><img src="https://my.home-assistant.io/badges/supervisor_add_addon_repository.svg" alt="Add the Roost File Manager App to Home Assistant"></a>
<a href="https://my.home-assistant.io/redirect/hacs_repository/?owner=HRadhi4&repository=Roost-File-Manager&category=integration"><img src="https://my.home-assistant.io/badges/hacs_repository.svg" alt="Open the Roost File Manager integration in HACS"></a>
</p>

<p align="center">
  <img src="docs/screenshots/phone-home.png" width="200" alt="Your folders first, then files by type">
  <img src="docs/screenshots/phone-browse.png" width="200" alt="Holiday photos with previews">
  <img src="docs/screenshots/phone-editor.png" width="200" alt="Editing automations.yaml">
  <img src="docs/screenshots/phone-dark.png" width="200" alt="Dark mode">
</p>

## What it does

| | |
|---|---|
| **Browse** | Your folders come first (Home Assistant, Media, Shared, Backups, Apps' files, Certificates), as a list on phones and a grid on tablets, with picture previews, favourites, recent files, a storage bar and how many folders and files each one holds. |
| **By type** | Photos, Videos, Music, Documents, Archives and Drawings from all your folders in one place, newest first, with **Open its folder** to jump to where each one lives. Photos show **by month or on a map**; the map is part of the App, so nothing leaves your home. **Albums** put photos from different folders together without moving them. |
| **Tags** | Put a name and a colour on files and folders to group them your own way. Tags follow when things are renamed or moved. |
| **Upload in one tap** | Choose files, take a photo, or drop files onto the page. Big files go up in pieces and carry on after a dropped Wi-Fi connection. |
| **Everyday file work** | One **New** button for a folder, an empty file or a server. Rename, rename many at once (date + number, add or replace words), copy, cut, paste, move, download, details, **hide** and show again. **Save from a link** puts a file from a web address straight into the folder. Select all, **swap** what is selected, or select everything **between** two files. Keyboard: Ctrl+C / X / V / A, Delete, F2. |
| **Lock with a password** | Put files in a locked 7z (AES-256) that only opens with the password, and send the originals to the bin if you like. |
| **Recycle bin** | Deleting moves things to the bin for 30 days (you choose), with Undo right after and Restore later. |
| **Archives** | Look inside ZIP, RAR, 7z, TAR, TAR.GZ, TAR.BZ2 and GZ without unpacking, and open any file in them. Extract all or only the parts you tick. Make ZIP (with password), 7z (with password) or TAR.GZ. **Home Assistant backups** show what they hold (Home Assistant, folders, each app by name); look inside any part and take out single files, also from backups protected with a backup key. **Compare with now** shows what changed since the backup and brings back single files. |
| **Easy code editor** | Works like VS Code, only easier: a small bar over selected text, Select more (word, line, block, all), several cursors, move lines, comment, go to line. Problems are written right on their line. Devices and actions are checked against your home, with the right name suggested. Colours, line numbers, indentation guides, undo and redo, find and replace. Mistakes are found as you type, in plain words, with a one-tap **Fix it** where Home Assistant would refuse a word. **Check with Home Assistant** before restarting, and **reload** automations, scripts or all YAML right after saving. Templates are coloured, and **Try a template** shows what one gives right now. Suggestions for devices, actions and each action's settings (with what they do), trigger and condition kinds, and `!secret` names; a missing secret is marked. Tap a device for its state, tap an `!include` to open that file, and **Jump to** any automation by name. Ready pieces (automation, trigger, condition, action, script). Typing helpers for tablets. Saving is checked first, with compare and take-back from older copies. |
| **Find and replace** | Change a word in all your files, automations, scripts and dashboards at once, for example after a device got a new name. See every place first, untick what should stay, and undo it all with one tap. |
| **Clean-up helper** | Finds pictures nothing uses, integrations that aren't running, unused dashboard cards and old copies. You choose what goes to the bin. |
| **Viewers** | Photos, videos and music open in a small window over your files, full screen with one press, and **play on a TV or speaker**: the ones in Home Assistant, AirPlay and Google Cast. Pictures you **swipe through** like a gallery (pinch or double-tap to zoom, slideshow, arrow keys), with the photo's date, camera and place, and **crop and resize** (save as a copy or replace the original, which goes to the bin). **Word, Excel and PowerPoint** previews, **CSV as a table you can change** (sort, find, edit cells), and **Markdown as a finished page**. A **log viewer** with errors in red and new lines as they are written. SVG with code view, sound with waveform and video, PDF with find, and drawings: DWG and DXF in full, with blocks, layers and measuring. |
| **Search** | By name and by words inside files, with quick filters: pictures, drawings, documents, big files, this week. |
| **Storage map** | A colour map of what fills each folder (tap any block for its name and size, tiny folders grouped as Others), what fills the drive by type of file, the biggest files, and copies of the same file. |
| **Two panes** | On tablets and computers: two folders side by side, or a folder and a server. Drag across to copy (hold Shift to move). |
| **Network** | **Windows and NAS shared folders (SMB)**, FTP, FTPS and SFTP servers. Open files on them directly, and **change text files and tables there**. **Send to a server** from any file's menu, and copy from one server straight to another. Shares added in Home Assistant's own *Network storage* show up here too. |
| **Share links** | Send a file, **a whole folder** or a photo album to someone for 1 hour, 1 day or 7 days, with an optional 4-number PIN, and a notification when it is downloaded. Links open through Home Assistant (anywhere with Nabu Casa) or at your own address. Off until an admin switches it on. |
| **Let other devices in (FTP)** | Open your folders from a phone or computer app (Files, Finder, File Explorer, FileZilla). Off until an admin switches it on; you choose the folders, look only or look and change. Protected files never show, deleted and replaced files go to the bin, five wrong passwords block that device, and encryption (FTPS) can be required. |
| **Rules** | Keep folders tidy on their own (remove files older than a number of days, or keep only the newest), and send new files to a server every hour, day or week. |
| **On your dashboard** | With the integration, the **Roost Files** card in [Roost Cards](https://github.com/HRadhi4/Roost-card) shows a folder, the newest camera pictures or a photo slideshow. Everyone sees only what you let them open. |
| **Automations** | A Home Assistant integration (in HACS) with actions to copy, move, delete, rename, zip, unzip and tidy; sensors for free space, folders and the recycle bin; and events when a new file arrives, an upload finishes or a share link is used. |
| **Your way** | Light, dark or system look. English, Arabic (right to left), French, Spanish, Russian and Chinese. Full screen. Roost icons. |

<p align="center">
  <img src="docs/screenshots/tablet-home.png" width="420" alt="The Files start screen on a tablet">
  <img src="docs/screenshots/tablet-browse.png" width="420" alt="A photo selected, with its side panel and everything you can do">
</p>

<p align="center">
  <img src="docs/screenshots/tablet-popup.png" width="420" alt="A photo in the small window over the files">
  <img src="docs/screenshots/tablet-cast.png" width="420" alt="Playing a video on a TV or speaker">
</p>

<p align="center">
  <img src="docs/screenshots/tablet-storage.png" width="420" alt="Storage map: what takes the space, and the biggest files">
  <img src="docs/screenshots/tablet-two-panes.png" width="420" alt="Two folders side by side, to drag files across">
</p>

<p align="center">
  <img src="docs/screenshots/tablet-editor.png" width="420" alt="The easy code editor, with ready pieces and safe saving">
  <img src="docs/screenshots/tablet-drawing.png" width="420" alt="A kitchen plan opened in the drawing viewer">
</p>

<p align="center">
  <img src="docs/screenshots/tablet-replace.png" width="420" alt="Find and replace in every file and dashboard at once">
  <img src="docs/screenshots/tablet-cleanup.png" width="420" alt="Clean-up helper: pictures, integrations and cards nothing uses">
</p>

<p align="center">
  <img src="docs/screenshots/tablet-map.png" width="420" alt="Photos on a map that is part of the App">
  <img src="docs/screenshots/tablet-log.png" width="420" alt="The log with errors in red and warnings in yellow">
</p>

<p align="center">
  <img src="docs/screenshots/tablet-compare.png" width="420" alt="A backup compared with now: what is different, missing or new">
  <img src="docs/screenshots/tablet-server-table.png" width="420" alt="A table on a NAS, changed and saved there">
</p>

<p align="center">
  <img src="docs/screenshots/tablet-zip.png" width="420" alt="Looking inside a ZIP before unpacking">
  <img src="docs/screenshots/tablet-settings.png" width="420" alt="Settings: look, language, folders and safety">
</p>

<p align="center">
  <img src="docs/screenshots/phone-upload.png" width="150" alt="Upload: choose files, take a photo or make a folder">
  <img src="docs/screenshots/phone-storage.png" width="150" alt="Storage map on a phone">
  <img src="docs/screenshots/phone-crop.png" width="150" alt="Crop and resize a picture">
  <img src="docs/screenshots/phone-help.png" width="150" alt="What can I do here? on every page">
  <img src="docs/screenshots/phone-photos.png" width="150" alt="Photos by month">
  <img src="docs/screenshots/phone-albums.png" width="150" alt="Albums from different folders">
  <img src="docs/screenshots/phone-search.png" width="150" alt="Search finds words inside files too">
  <img src="docs/screenshots/phone-arabic.png" width="150" alt="Arabic, right to left">
</p>

## Safe by design

- **Only through Home Assistant.** As an App it answers only Home Assistant's own sign-in proxy, so it is never open on your network.
- **Each person gets their own access.** Admins have everything. Others get nothing until an admin chooses, per place: look only, look and upload, or everything.
- **Locked folders stay locked.** Nothing outside the folders you allow can be reached, not with `..` tricks and not through links.
- **Protected files.** `secrets.yaml`, keys and certificates open only for admins who confirm their Home Assistant password, for 10 minutes. They are never searched inside, never put in shared ZIPs, and never sent to a server unless opened just then.
- **Archives can't hurt you.** Entries that try to write outside the folder are skipped, links are never unpacked, and an archive that unpacks to far more than it claims is stopped.
- **Nothing runs from your files.** HTML and scripts open as plain text; SVG pictures are sandboxed.
- **Passwords for servers** are stored encrypted with a key only the App holds. SFTP servers are remembered by their key, and a changed key is refused.
- **Everything is noted** in an activity log that admins can read.
- **Nothing loads from the internet.** Fonts and icons are built in.

## Install

📖 **[Step-by-step guide with pictures](docs/INSTALL.md)**

### Home Assistant OS or Supervised (also inside a VM)

[![Add this repository to your Home Assistant](https://my.home-assistant.io/badges/supervisor_add_addon_repository.svg)](https://my.home-assistant.io/redirect/supervisor_add_addon_repository/?repository_url=https%3A%2F%2Fgithub.com%2FHRadhi4%2FRoost-File-Manager)

Or by hand: open **Settings › Apps**, open the store, then **⋮ › Repositories**, add `https://github.com/HRadhi4/Roost-File-Manager` and close.

Then find **Roost File Manager**, press **Install**, then **Start**, and switch on **Show in sidebar**.

Open **Files** in the sidebar. Admins can choose who may use it in **Settings › Who can use it**.

### Home Assistant in Docker (no Apps section)

Run the same program next to it and sign in with your Home Assistant account. Mount Home Assistant's folder and start [`docker/compose.yaml`](docker/compose.yaml). It finds Home Assistant by itself and shows the same places as the App: Home Assistant, Media, Shared, Backups and Apps' files. You can rename the places, add your own (even the whole Docker server) or make them look-only.

**Full guide: [docs/DOCKER.md](docs/DOCKER.md)**

### The integration, for automations (HACS)

The App does the file work; the small **Roost File Manager** integration lets automations use it.

1. In HACS, search for **Roost File Manager** and download it (or add this repository as a custom repository of type *Integration*), then restart Home Assistant.
2. With the App installed, Home Assistant shows **Roost File Manager** under *Settings › Devices & services › Discovered*. Press **Add**. Nothing to type.
3. Without the App (Docker install): **Add integration › Roost File Manager**, type the App's address and paste the key from the App's *Settings › Automations › Show the key*.

What you get:

- **Actions:** `roost_file_manager.copy`, `move`, `delete`, `create_folder`, `rename`, `make_archive`, `extract`, `clean_folder` and `run_rule`. Paths are written as in the App, like `media/camera/front.jpg`. Only admins can call them; automations always can.
- **Sensors:** free space, used space, space used (%), recycle bin size and items, active share links, tasks running, and the size of each folder.
- **Events:** `roost_file_manager_file_added` (a new file in a folder you watch, set in the App's *Settings › Automations*), `roost_file_manager_upload_done`, `roost_file_manager_share_downloaded` and `roost_file_manager_rule_done`.

Automations can't open protected files, change settings, unlock anything, make share links or reach servers directly. Their work shows in the activity log as *Home Assistant automations*.

```yaml
# Tell me when a new picture arrives from the doorbell camera
triggers:
  - trigger: event
    event_type: roost_file_manager_file_added
    event_data:
      folder: media/doorbell
actions:
  - action: notify.mobile_app_phone
    data:
      message: "New doorbell picture: {{ trigger.event.data.name }}"
```

```yaml
# Every night at 2:00, remove camera clips older than 14 days
triggers:
  - trigger: time
    at: "02:00:00"
actions:
  - action: roost_file_manager.clean_folder
    data:
      path: media/camera
      older_than_days: 14
```

## Help

Full help is in [the App's documentation](roost_file_manager/DOCS.md). Problems and ideas: [open an issue](https://github.com/HRadhi4/Roost-File-Manager/issues).

Part of the Roost family: [Roost Cards](https://github.com/HRadhi4/Roost-card) · [Roost Builder](https://github.com/HRadhi4/Roost-Builder) · [Athom Hub](https://github.com/HRadhi4/Athom-Hub).

Support the work on [Patreon](https://www.patreon.com/c/HRadhi4).

## Licence

MIT. Fonts: Inter, JetBrains Mono and IBM Plex Sans Arabic, under the SIL Open Font License. Word previews use [docx-preview](https://github.com/VolodymyrBaydalka/docxjs) (Apache 2.0) and Office files are read with [JSZip](https://github.com/Stuk/jszip) (MIT). Shared folders (SMB) are opened by `rfm-smb`, a small helper in this repo built on [smb-rs](https://github.com/afiffon/smb-rs) (MIT). The map in Photos uses country shapes from [Natural Earth](https://www.naturalearthdata.com) (public domain) and town names from [GeoNames](https://www.geonames.org) (CC BY 4.0).

The App's image also carries `dwg2dxf` from [GNU LibreDWG](https://github.com/LibreDWG/libredwg) (version 0.13.4), unchanged, to open DWG drawings. It is a separate program under the GNU GPL version 3 or later, run on its own. Its licence and the exact source address are in the image at `/usr/share/doc/libredwg/`.

It also carries a small build of [FFmpeg](https://ffmpeg.org) 7.1.1 with [x264](https://www.videolan.org/developers/x264.html), made only for what the players need, to play videos the browser can't (MKV, AVI, WMV, HEVC and older codecs). They are separate programs under the GNU GPL version 2 or later, run on their own. Their licences and exact source addresses are in the image at `/usr/share/doc/ffmpeg/`.
