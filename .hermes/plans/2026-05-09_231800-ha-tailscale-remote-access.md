# Plan: Home Assistant Remote Access via Tailscale

## Goal

Replace Nabu Casa cloud subscription with Tailscale mesh VPN for remote access to Home Assistant running on a Raspberry Pi 4 — at zero recurring cost.

## Current Context / Assumptions

| Item | Detail |
|------|--------|
| HA hardware | Raspberry Pi 4 |
| HA install type | **HA OS** (confirmed) — Tailscale will be installed as official add-on |
| Local network | Behind NAT (CGNAT or standard — doesn't matter for Tailscale) |
| Current remote access | Nabu Casa subscription (cloud relay) |
| Client devices | At minimum: user's phone, possibly laptop/desktop, tablet |
| Tailscale free tier | 100 devices, 3 users — more than enough for personal use |

## Why Tailscale is a great fit

- **Zero config networking**: No port forwarding, DDNS, or public IP needed. Works behind CGNAT, double NAT, carrier-grade firewalls.
- **WireGuard under the hood**: Encrypted, fast, low overhead — great for RPi4.
- **MagicDNS**: Each device gets a stable hostname like `homeassistant.tailnet-xxxx.ts.net` — no memorizing IPs.
- **Companion app support**: The HA companion apps (iOS/Android) can connect over Tailscale seamlessly. Just enable "Use Tailscale" in app settings or connect to the Tailscale IP.
- **Free for personal use**: Up to 100 devices and 3 users on the free plan.
- **No cloud relay latency**: Direct peer-to-peer connections where possible (NAT traversal). Faster than Nabu Casa's relay.
- **Access to ALL local services**: Not just HA — you also get SSH to the Pi, any other web UIs, SMB, etc. from anywhere.

## Showstopper Check

| # | Risk | Verdict |
|---|------|---------|
| 1 | **HA install type incompatibility** | ✅ Not a showstopper. Tailscale works with all HA install methods (OS add-on, container host install, supervised). |
| 2 | **Companion app can't connect over Tailscale** | ✅ Works. iOS/Android HA apps support custom base URL — point it at the Tailscale IP/hostname. |
| 3 | **Google Home / Alexa voice integration lost** | ✅ Not applicable — user doesn't use cloud voice assistants. Plans to build **local voice** with ESP32 boards (Wyoming/Satellite protocol), which works entirely on LAN and is unaffected by Tailscale or loss of Nabu Casa. |
| 4 | **Remote notification delivery** | ⚠️ Nabu Casa handles push notifications for HA mobile app. Without it, the companion app can still receive notifications IF the app maintains a persistent connection to HA via Tailscale. This generally works but is less reliable than cloud-relayed push. |
| 5 | **SSL/HTTPS certificate** | ⚠️ HA expects HTTPS for many features (camera streams, PWAs, some integrations). Tailscale can provide certs via `tailscale cert` for your MagicDNS name, or you can use the built-in HA self-signed cert. |
| 6 | **RPi performance overhead** | ✅ WireGuard is very lightweight. Negligible impact on RPi4. |
| 7 | **Tailscale going away / pricing change** | Low risk. Open source (mostly), huge user base, well-funded. Even if they change pricing, you can export config and switch to plain WireGuard or Headscale. |

### Voice Assistant (ESP32 local voice — future plan)

The user plans to set up **local voice assistants** using ESP32 boards with microphones/speakers. This uses the **Wyoming protocol** (HA's native voice satellite system) and communicates entirely over the local network — no cloud service needed. This is fully compatible with Tailscale and doesn't require Nabu Casa at all.

Key integrations: Wyoming Protocol + Whisper (STT) + Piper (TTS), all running locally on the RPi4 or offloaded to another machine.

## Step-by-Step Plan

### Phase 0: Pre-flight (5 min)

1. **Confirm HA install type**:
   - ✅ Confirmed: **HA OS** — proceed with Option A (official add-on)

2. **Create a Tailscale account**:
   - Go to https://login.tailscale.com/start
   - Sign up with Google, Microsoft, GitHub, or Apple
   - This is your "tailnet" — your private network

3. **Cancel Nabu Casa** (or let it lapse):
   - Settings → Home Assistant Cloud → Manage subscription → Cancel
   - **Do this AFTER Tailscale is working**, not before

### Phase 1: Install Tailscale on RPi4 (15-30 min)

**Option A: HA OS (most likely)**

1. In HA UI: Settings → Add-ons → Add-on Store
2. Search for "Tailscale" — install the **official community add-on** by the Tailscale team
3. Configure the add-on:
   - Set `accept_dns: false` (keep your local DNS resolver to avoid breaking local name resolution)
   - Optionally set `advertise_routes` if you want to access other LAN devices through the Pi
4. Start the add-on
5. Open the Tailscale add-on → click "Log in" link → authenticate in browser
6. Verify: the Pi should now appear in your Tailscale admin console at https://login.tailscale.com/admin/machines

**Option B: HA Container / Supervised / Generic Linux**

1. SSH into the Pi
2. Run:
   ```bash
   curl -fsSL https://tailscale.com/install.sh | sh
   sudo tailscale up
   ```
3. Follow the auth link in the terminal
4. Verify the machine appears in the Tailscale admin console

### Phase 2: Install Tailscale on Client Devices (10-15 min)

Install Tailscale on every device you want to access HA from:

| Device | Install Method |
|--------|---------------|
| **Android** | Play Store → "Tailscale" → sign in → enable VPN |
| **iOS** | App Store → "Tailscale" → sign in → add VPN profile |
| **Windows** | `winget install Tailscale.Tailscale` or download from tailscale.com |
| **macOS** | App Store or `brew install --cask tailscale` |
| **Linux** | Same install script as above |

After installing on each device:
1. Sign in with the same account
2. Enable the Tailscale VPN (toggle on)
3. Each device gets a 100.x.x.x IP and a `device-name.tailnet-xxxx.ts.net` hostname

### Phase 3: Configure HA Companion App (5-10 min)

1. **On your phone**: Open HA Companion App settings
2. Change the external URL to: `https://homeassistant.tailnet-xxxx.ts.net:8123`
   - Or use the Tailscale IP: `https://100.x.x.x:8123`
3. The app will now use Tailscale when you're off Wi-Fi
4. **Keep the internal URL** pointing to the local IP for when you're at home (app auto-switches)

> **Tip**: In the companion app, under **Settings → Connection**, you can set:
> - **Internal URL**: `http://192.168.x.x:8123` (your local LAN IP)
> - **External URL**: `https://homeassistant.tailnet-xxxx.ts.net:8123` (Tailscale)
>
> The app automatically uses the right one based on network context.

### Phase 4: HTTPS Certificate (10 min, recommended but optional)

For the best experience (no browser warnings, camera streaming, PWA support):

1. SSH into the Pi (or use the Tailscale add-on terminal)
2. Run:
   ```bash
   tailscale cert homeassistant.tailnet-xxxx.ts.net
   ```
3. This generates a Let's Encrypt cert via Tailscale's DNS challenge (no public port needed)
4. Place the cert files in HA's config:
   ```yaml
   # configuration.yaml
   http:
     ssl_certificate: /ssl/fullchain.pem
     ssl_key: /ssl/privkey.pem
   ```
5. Restart HA

### Phase 5: Validate Everything (10 min)

Test from a device **on cellular / outside your Wi-Fi**:

- [ ] Tailscale connected (check toggle is ON)
- [ ] Can ping the Pi: `ping homeassistant.tailnet-xxxx.ts.net`
- [ ] Can open HA in browser: `https://homeassistant.tailnet-xxxx.ts.net:8123`
- [ ] HA Companion app connects and loads dashboard
- [ ] Push notifications still arrive (send a test notification from HA)
- [ ] Automations fire correctly
- [ ] Camera streams load (if applicable)
- [ ] SSH into Pi via Tailscale IP works

### Phase 6: Cleanup

- [ ] Cancel Nabu Casa subscription (only after Phase 5 passes!)
- [ ] Remove any old port forwarding rules on your router (if you had any)
- [ ] Document your Tailscale MagicDNS hostname in your notes
- [ ] (Optional) Set up Tailscale on other family members' devices if they need access

## Optional Enhancements

| Enhancement | Description |
|-------------|-------------|
| **Tailscale Serve** | Expose HA on a clean URL like `https://ha.tailnet-xxxx.ts.net` without specifying port 8123 |
| **Tailscale Funnel** | If you ever need to share HA with someone NOT on your tailnet (e.g., a guest) — makes a service public via Tailscale's edge network. Use with caution. |
| **Subnet router** | Advertise your entire LAN (e.g., `192.168.1.0/24`) through the Pi so you can access printers, other devices, IP cameras etc. from anywhere |
| **Exit node** | Use the Pi (or another device) as a VPN exit node for internet traffic |
| **Headscale** | Self-hosted Tailscale control server if you ever want full independence from Tailscale's SaaS |

## Cost

| Item | Cost |
|------|------|
| Tailscale (personal) | **Free** (up to 100 devices) |
| Nabu Casa savings | **~$65/year** (or whatever you're paying) |
| Total | **$0** |

## Resolved Questions

1. **Voice control** — ✅ Not using cloud voice. ESP32 local voice (Wyoming protocol) is fully compatible and doesn't need Nabu Casa.
2. **Other household members** — TBD based on your situation. Free tier supports 3 users.
3. **HA install type** — ✅ HA OS confirmed. Tailscale add-on route.
4. **Cloud backups** — ✅ Already using Google Drive integration for backups. No dependency on Nabu Casa.

## Remaining Open Questions

5. **Tailscale always-on on mobile**: The Tailscale app runs as a VPN on phones. On iOS, VPNs can be killed by the OS to save battery. Enable "On Demand" in Tailscale settings to auto-reconnect.
6. **Other household members**: Anyone else need remote access? If so, install Tailscale on their devices too (up to 3 users on free plan).

## Timeline

| Phase | Time |
|-------|------|
| Phase 0: Pre-flight | 5 min |
| Phase 1: Install on RPi4 | 15-30 min |
| Phase 2: Install on clients | 10-15 min |
| Phase 3: Configure HA app | 5-10 min |
| Phase 4: HTTPS cert | 10 min |
| Phase 5: Validate | 10 min |
| Phase 6: Cleanup | 5 min |
| **Total** | **~1-1.5 hours** |
