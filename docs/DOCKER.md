# Roost File Manager in Docker

Use this guide when Home Assistant has no **Apps** section: Home Assistant Container (Docker) or Home Assistant Core. People sign in with their own Home Assistant account. Roost File Manager shows the same places and screens as the Home Assistant App.

If your Home Assistant does have an Apps section (Home Assistant OS or Supervised), install the App instead. See the [README](../README.md#install).

---

## 1. The quick way

1. Make a folder for it on your Docker server, for example `~/roost-file-manager`.
2. Save [`docker/compose.yaml`](../docker/compose.yaml) into it.
3. In that file, change `/path/to/homeassistant/config` to your Home Assistant folder: the one with `configuration.yaml` in it.
4. Start it:

   ```sh
   docker compose up -d
   ```

5. Open `http://<your server>:8099`. It takes you to Home Assistant to sign in, then back.

That's all. Roost File Manager finds Home Assistant by itself, and the Files page shows:

| Place | Comes from | Shown when |
| --- | --- | --- |
| **Home Assistant** | `/config` (or `/homeassistant`) | that folder has `configuration.yaml` |
| **Media** | `/media` | it is mounted |
| **Shared** | `/share` | it is mounted |
| **Backups** | `/backup` | it is mounted |
| **Apps' files** | `/addon_configs` | it is mounted |
| **Certificates** (look only) | `/ssl` | it is mounted |
| *your folder's name* | anything under `/files/...` or `/mnt/...` | it is mounted |
| **Docker server** | `/host` | you mount the server's root there |

The log lists the places it found, and the Home Assistant it found:

```sh
docker logs roost-file-manager
```

## 2. With `docker run`

```sh
docker run -d --name roost-file-manager --restart unless-stopped \
  -p 8099:8099 -p 8100:8100 \
  -e RFM_MODE=standalone \
  -v ~/roost-file-manager/data:/data \
  -v /path/to/homeassistant/config:/config \
  -v /path/to/media:/media \
  ghcr.io/hradhi4/amd64-roost-file-manager:latest
```

On a Raspberry Pi or another ARM computer, use `aarch64-roost-file-manager` instead of `amd64-roost-file-manager`.

## 3. How it finds Home Assistant

**Its folder.** It uses the first of these that holds `configuration.yaml` (or a `.storage` folder): `/homeassistant`, `/config`, `/ha`, `/hass`, then any folder one level inside `/files`, `/mnt`, `/host` or `/srv`. So `-v /docker/ha:/files/ha` works too.

**Its address.** It tries, in this order:

1. `http://homeassistant:8123`, `http://home-assistant:8123` and `http://hass:8123`: Home Assistant in the same compose file or Docker network
2. `http://host.docker.internal:8123` and `http://172.17.0.1:8123`: Home Assistant on the same server with `network_mode: host`
3. `http://localhost:8123`: both containers with `network_mode: host`
4. `http://homeassistant.local:8123`

If none answers, the log says **Home Assistant not found by itself**. Set `RFM_HA_URL` to fix it.

**Signing in.** Your browser is sent to Home Assistant's sign-in page. When Home Assistant was found by a name only containers know (like `homeassistant`), the browser uses the same server as Roost File Manager, on port 8123. If your Home Assistant opens at another address (another port, or a domain), set `RFM_HA_BROWSER_URL`.

## 4. Choosing your own places

`RFM_ROOTS` replaces the automatic list. Write `Name=path`, with a comma between places. Add `:ro` to make a place look-only.

```yaml
RFM_ROOTS: "Home Assistant=/config,Media=/media,Docker server=/host:ro,Camera clips=/files/clips"
```

- The name is shown as you write it, so you can call `/host` **Docker server**, **NAS** or anything else.
- `Home Assistant`, `homeassistant` and `config` all mean Home Assistant's folder. It gets the same picture and note as in the App.
- `media`, `share`, `backups` and `apps` get the App's names: Media, Shared, Backups and Apps' files.
- Each path is a folder **inside the container**, so mount it in `volumes` first.

### Showing the whole Docker server

Mount the server's root and give it a name:

```yaml
volumes:
  - /:/host            # everything can be changed
  # - /:/host:ro       # or look only
```

Without `RFM_ROOTS` it shows as **Docker server**, after the Home Assistant places. You can also name it yourself with `RFM_ROOTS: "Docker server=/host"`.

Only do this if everyone you let in is someone you'd trust with the whole server. You choose who may use Roost File Manager in **Settings › Who can use it**. Protected files (like Home Assistant's `.storage` and `secrets.yaml`) stay protected wherever they are.

## 5. All settings

| Setting | What it does | Default |
| --- | --- | --- |
| `RFM_MODE` | `standalone` for Docker | `standalone` (`app` inside Home Assistant) |
| `RFM_HA_URL` | Home Assistant's address **as this container reaches it** | found by itself (section 3) |
| `RFM_HA_BROWSER_URL` | Home Assistant's address **as your browser opens it**, for signing in | worked out from the two addresses |
| `RFM_PUBLIC_URL` | The address you open Roost File Manager at | the address in your browser |
| `RFM_ROOTS` | Your own list of places (section 4) | found by itself |
| `RFM_HA_TOKEN` | A long-lived token from your Home Assistant profile, for device names in the code editor | none |
| `RFM_DATA` | Where it keeps its own settings, bin and previews | `/data` |
| `RFM_PORT` | The App's port | `8099` |
| `RFM_SHARE_PORT` | The port for share links | `8100` |
| `RFM_LOG` | How much it writes to the log: `info`, `debug` or `warn` | `info` |

Set `RFM_PUBLIC_URL` when Roost File Manager sits behind a reverse proxy that changes its address, for example `https://files.example.com`.

## 6. Behind a reverse proxy (HTTPS)

Pass the usual headers, and allow WebSockets and large uploads. For example, with nginx:

```nginx
location / {
    proxy_pass http://127.0.0.1:8099;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
    client_max_body_size 0;
    proxy_request_buffering off;
}
```

Then set `RFM_PUBLIC_URL` to the proxy's address.

## 7. Updating

```sh
docker compose pull && docker compose up -d
```

Your settings, recycle bin and share links live in the `data` folder and are kept.

## 8. Automations

Install the **Roost File Manager** integration from HACS. Then go to **Add integration › Roost File Manager**, type `http://<your server>:8099`, and paste the key from **Settings › Automations › Key for automations**. See the [README](../README.md#the-integration-for-automations-hacs).

## 9. If something doesn't work

| You see | Try |
| --- | --- |
| **Home Assistant not found by itself** in the log | Set `RFM_HA_URL` to an address the container can reach, for example `http://192.168.1.10:8123`. |
| The sign-in page doesn't open | Set `RFM_HA_BROWSER_URL` to the address you open Home Assistant at. |
| **Home Assistant did not accept the sign-in** | Open Roost File Manager at one address only, or set `RFM_PUBLIC_URL` to that address. |
| A place is missing | Check the folder is mounted in `volumes` and listed by `docker logs roost-file-manager`. |
| Files can't be changed | Mount without `:ro`, and make sure the folder can be written by the container. |
| Videos that aren't MP4 don't play | They play once the update with FFmpeg is installed. Run `docker compose pull` again. |
