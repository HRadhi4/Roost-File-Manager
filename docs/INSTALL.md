# How to install Roost File Manager

Roost File Manager comes in two parts:

- **The App** is the file manager itself: the **Files** screen in your sidebar.
- **The integration** is optional. It lets automations use the App, with sensors, actions and events.

Install the App first, then the integration. The pictures below come from a real Home Assistant.

---

## Part 1: The App

### 1. Add the repository

Press this button and then **Add**:

[![Add this repository to your Home Assistant](https://my.home-assistant.io/badges/supervisor_add_addon_repository.svg)](https://my.home-assistant.io/redirect/supervisor_add_addon_repository/?repository_url=https%3A%2F%2Fgithub.com%2FHRadhi4%2FRoost-File-Manager)

![Add app repository](install/1-add-app-repository.jpg)

To add it by hand instead:

1. Open **Settings › Apps › App store**.
2. Open **⋮ › Repositories**.
3. Paste `https://github.com/HRadhi4/Roost-File-Manager` and press **Add**.

### 2. Find the App

Type **Roost** in the store's search box and open **Roost File Manager**.

If it doesn't show up, open **⋮ › Check for updates** and search again.

![Find the App](install/2-find-the-app.jpg)

### 3. Install it

Press **Install**. The first install takes a minute or two.

![Install the App](install/3-install-the-app.jpg)

### 4. Start it

Press **Start**, then switch on:

- **Show in sidebar**, so **Files** is one tap away.
- **Watchdog**, so the App starts again by itself if it ever stops.

![Start the App](install/4-start-the-app.jpg)

### 5. Open it

Open **Roost File Manager** in the sidebar. You'll see your folders, a search box and how full the disk is.

![The Files screen](install/8-open-files.jpg)

Only admins can use it at first. To let other people in, go to **Settings › Who can use it**.

---

## Part 2: The integration

### 6. Add it to the Marketplace (HACS)

Until Roost File Manager is on the HACS default list, add it by link:

1. Open **Marketplace** (HACS).
2. Press the **link** button at the top right.
3. Paste `https://github.com/HRadhi4/Roost-File-Manager` and press **Add**.

![Add to the Marketplace](install/5-add-to-marketplace.jpg)

### 7. Install it

Search for **Roost File Manager**, open it and press **Install**.

![Install the integration](install/6-install-integration.jpg)

If your Marketplace asks you to restart Home Assistant, restart it.

**Installing it by hand (without HACS):**

1. Download the latest release.
2. Copy the folder `custom_components/roost_file_manager` into your `config/custom_components` folder.
3. Restart Home Assistant.

### 8. Connect it

The App tells Home Assistant it's there. In **Settings › Devices & services**, **Roost File Manager** shows under **Discovered**.

Press **Add**, then **Submit**. There's nothing to type.

![Connect](install/7-connect.jpg)

**Home Assistant in Docker (no Apps):** first set up Roost File Manager itself with the [Docker guide](DOCKER.md). Then:

1. Press **Add integration › Roost File Manager**.
2. Type the App's address, for example `http://192.168.1.20:8099`.
3. Paste the key from the App's **Settings › Automations › Key for automations**.

You now have:

- **Sensors** for free space, used space, the recycle bin, share links, running tasks and the size of each folder.
- **Actions** you can use in automations: copy, move, delete, create folder, rename, make archive, extract, clean folder and run rule.
- **Events** when a new file arrives, an upload finishes, a share link is downloaded or a rule runs.

See the [README](../README.md#the-integration-for-automations-hacs) for automation examples.

---

## Something not working?

- **The App isn't in the store:** open **⋮ › Check for updates** in the App store, then search again.
- **"Couldn't reach the App":** check that the App shows **Running** on its page.
- **"That key is not right":** the key changed in the App. Copy it again from **Settings › Automations**.

Still stuck? [Open an issue](https://github.com/HRadhi4/Roost-File-Manager/issues).
