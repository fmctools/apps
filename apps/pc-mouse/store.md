Turn your watch into a trackpad for your PC. Swipe on the round pad to move the pointer, tap to click, hold still to drag, use the LMB and RMB buttons for clicks, and scroll with the arrow buttons or the round crown.

- **Swipe** on the pad: moves the pointer. The finger dot follows your thumb inside the ring.
- **Tap** the pad: left click. **LMB** / **RMB** buttons: left / right click.
- **Hold still** on the pad for half a second: the left button is held down, so moving your finger drags (files, windows, text); lift to drop. The status line says "Drag".
- **▲ / ▼** buttons: scroll up / down; hold to keep scrolling. Turn the **crown** up or down to scroll in fine steps, one wheel step per detent.
- The status line at the top says whether the PC is reachable: "Ready 2x", "Set up on phone", "Allow on phone", "Offline", "Check token" and so on.

## Requirements

- The [patched firmware](/firmware) and the [App Loader](/firmware) new enough for touch moves (the app says "Update the App Loader" on an older one).
- [FMC Companion](https://github.com/fmctools/companion) on the phone, to pass the watch's requests on and to hold the settings page.
- The small PC server in this app's folder, `server/pc_mouse_server.py` (Python 3.10+ and `pynput`), running on the PC you want to control.
- An **HTTPS** address for that server whose certificate the phone trusts: FMC Companion only sends `https://` requests and checks the certificate, so a bare `http://192.168.x.x` or a self-signed certificate does not work. A tunnel does the job: for example `cloudflared tunnel --url http://127.0.0.1:8765` (Cloudflare gives back an `https://…trycloudflare.com` address), or `tailscale serve --bg --https=443 http://127.0.0.1:8765` (`https://<pc>.<tailnet>.ts.net`). Or run the server with `--tls-cert`/`--tls-key` for a domain and a real certificate of your own.

## Setup

1. On the PC:

   ```
   pip install -r server/requirements.txt
   python server/pc_mouse_server.py --token YOUR-SECRET
   cloudflared tunnel --url http://127.0.0.1:8765
   ```

   Keep the printed `https://…` address. (`--dry-run` only prints commands; `--help` lists the options.)
2. In FMC Companion, open **PC Mouse → Settings**: paste the `https://…` address, type the same token under "Token", pick a speed and Save. "Test the server" should answer "The server answers." and asks you to allow the host if it has not been allowed yet.
3. On the app's page in FMC Companion, turn on the `http:<host>` switch (if it is still off). The watch shows "Allow on phone" until you do.
4. Open **PC Mouse** on the watch: "Ready 2x" means go.
