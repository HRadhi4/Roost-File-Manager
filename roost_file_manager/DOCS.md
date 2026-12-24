# Roost File Manager

A friendly, safe file manager for Home Assistant.

## Getting started

After installing, press **Start** and switch on **Show in sidebar**. Open **Files** from the sidebar.

- **Admins** can do everything.
- **Other people** see nothing until an admin gives them access in **Settings › Who can use it**. For each place choose *Look only*, *Look and upload* or *Everything*. Home Assistant can at most be *Look only* for people who aren't admins.

## Places

| Place | What it is |
|---|---|
| Home Assistant | Your setup and YAML files (`/config`). |
| Media | Pictures, videos and sounds. Sounds here can be played on your speakers. |
| Shared | Files other Apps can use (`/share`). |
| Backups | Home Assistant backups. |
| Apps' files | Files that other Apps keep (`/addon_configs`). |
| Certificates | Security certificates (`/ssl`), look only and protected. |

An admin can switch any place off in **Settings › Folders it can reach**.

### NAS and Windows shared folders

Add them in Home Assistant itself: **Settings › System › Storage › Add network storage**. They then appear inside Media or Share and on the **Network** tab.

### FTP, FTPS and SFTP

Admins can add servers on the **Network** tab. Prefer SFTP or FTPS; plain FTP sends passwords readable. On tablets, use **Two panes** and drag between Home Assistant and the server.

## Drawings

DWG and DXF drawings open in full: blocks (doors, furniture, symbols), dimensions, text and layers. Drag to move, scroll or pinch to zoom, **Layers** to hide some, **Measure** to tap two points, **Fit** to see it all. A DWG is converted once and kept for quick opening. If one can't be read, its saved preview picture is shown instead.

## Protected files

`secrets.yaml`, keys (`.key`, `.pem`, `.p12`), Home Assistant's sign-in files and everything in Certificates are protected. Only admins can open them, after typing their Home Assistant password (and code, if two-step sign-in is on). They stay open for 10 minutes, and each opening is written in the activity log.

## Share links

Off until an admin switches them on in **Settings › Share links**. Then press and hold a file or folder, choose **Share** and send the link. There are two ways for links to open:

- **Through Home Assistant** (the easy way). Nothing to set up besides the Roost File Manager integration. With remote access on (Home Assistant Cloud by Nabu Casa, or your own outside address in Home Assistant's Network settings) links open anywhere. Without it they open only on your home Wi-Fi, and the App says so.
- **My own address.** Links are served on port **8100**: set a port for `8100/tcp` in this App's **Configuration › Network**, and type the address in **Address for links**. `http://` and your Home Assistant's IP address with `:8100` works on your home Wi-Fi only; for people elsewhere use your own domain, through your router or a secure tunnel.

The other person needs no account and sees only what you shared. Five wrong PINs stop a link, and switching share links off stops every link at once, whichever way it opens.

## Let other devices in (FTP)

Open your folders straight from a phone or computer app, such as Files on iPhone, Finder on a Mac, File Explorer on Windows or FileZilla. It is off until an admin switches it on in **Settings › Let other devices in (FTP)**:

1. Switch it on, keep or change the name, and press **Choose one** to set a password (at least 10 letters or numbers).
2. Choose the folders: *Off*, *Look only* or *Can change* for each. Home Assistant's own folder can at most be looked at, and Certificates are never shared.
3. Press **Save**, then type the address it shows (like `ftp://192.168.1.20:2121`) on your device, with that name and password.

Safe by design:

- Protected files (like `secrets.yaml`) are never shown and can't be touched.
- Deleting puts things in the recycle bin, and so does replacing a file.
- Five wrong passwords block that device for 15 minutes. Every sign-in and change is in the activity log.
- Encryption (FTPS) is always offered. Switch on **Only encrypted connections** to refuse plain FTP; the certificate's fingerprint is under **More**, so you can compare it with what your device shows.
- It uses port 2121 and 30100–30104. Keep those numbers the same in the App's **Network** settings. Nothing answers on them while FTP is off.

Use it at home only: don't open these ports to the internet on your router. From outside, use Home Assistant's own remote access or a VPN.

## Uploads

Uploads go in 8 MB pieces. If the connection drops, they carry on from where they stopped. If a file with the same name is already there, you are asked once: keep both, replace (the old one goes to the bin) or skip.

## The code editor

- Mistakes are found as you type. **Fix it** applies the suggested fix.
- Saving is checked first. If there are mistakes, nothing is changed (unless you choose *Save anyway*).
- A copy is kept before every save (the last 30). **Older versions › Compare** shows what changed and lets you take parts back.
- If the file changed somewhere else after you opened it, you are asked before anything is overwritten.

## Keyboard

| Keys | Does |
|---|---|
| Ctrl+C / Ctrl+X / Ctrl+V | Copy, cut, paste |
| Ctrl+A | Choose everything |
| Delete | Move to the bin |
| F2 | Rename |
| Esc | Stop choosing |
| Backspace | Up one folder |
| Ctrl+S (editor) | Save |

## Rules

*Settings › Automations › Rules* (admins). A rule works by itself:

- **Tidy a folder:** remove files older than a number of days, or keep only the newest ones. Before saving you see what it would remove right now. Removed files go to the recycle bin; protected and hidden files are never touched.
- **Send to a server:** each time, new or changed files from a folder go to a folder on one of your FTP, FTPS or SFTP servers.

Choose every hour, 6 hours, day or week, or press **Run now**.

## Automations

Install the **Roost File Manager** integration from HACS. Home Assistant finds the App by itself and offers it under *Settings › Devices & services*. It gives automations actions (copy, move, delete, rename, make or extract archives, tidy a folder, run a rule), storage sensors, and events. To get an event for each new file in a folder, add the folder under *Settings › Automations › Watch for new files*.

The key in *Settings › Automations* is only needed to connect by hand (Docker installs). **Make a new key** stops the old one at once.

## Privacy

Everything stays in your home. Nothing is loaded from the internet, and nothing is sent anywhere unless you connect a server, save from a link or make a share link.
