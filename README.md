<div align="center">

<img src="frontend/public/peps-vbc-logo.png" alt="PEPS VBC logo" width="180" />

# PEPS VBC Mail

**A self-hosted email client for PEPS VBC, built with React and Rust.**

Connects to any existing IMAP/SMTP mail server.

[![CI](https://github.com/pepsvbc/peps_mail/actions/workflows/ci.yml/badge.svg)](https://github.com/pepsvbc/peps_mail/actions/workflows/ci.yml)

[Club website](https://pepsvbc.ch/) · [Original project: oxi](https://github.com/c0h1b4/oxi)

</div>

## Features

- Multiple mailboxes, rich-text composing, attachments and full-text search.
- Live updates, address autocomplete, personal and shared distribution lists.
- English/French interface, light/dark themes and per-account preferences.
- Phone and desktop setup instructions at `/help`, including Apple Mail profiles.
- Optional FranklyMail administration for mailboxes, password recovery and server forwarding.

## Run with Docker

From the repository root:

```bash
[ -f .env ] || cp .env.example .env
# Fill in .env before starting.
docker compose up -d --build
```

Configure these in your private `.env`:

| Setting | Purpose |
| --- | --- |
| `IMAP_HOST`, `IMAP_PORT` | Incoming mail server |
| `SMTP_HOST`, `SMTP_PORT` | Outgoing mail server |
| `SETUP_IMAP_HOST`, `SETUP_SMTP_HOST` | Optional hostnames for the device setup guide and Apple profile only (e.g. `mx.pepsvbc.ch`). Empty values use the app's mail servers. Ports and TLS settings are shared with the app. Custom hostnames must serve a valid TLS certificate for that name. |
| `ALLOWED_EMAIL_DOMAINS` | Domains allowed to sign in, e.g. `pepsvbc.ch` |
| `LOGIN_DEFAULT_DOMAIN` | Optional domain for short logins such as `admin`; defaults to the sole allowed domain |
| `AFFILIATION` | Optional organization in default sender names: `AFFILIATION="PEPS VBC"` makes `user@example.com` display as `User - PEPS VBC`. Existing empty names are filled at sign-in; custom names are preserved. Automated FranklyMail emails use the same naming rule for their sender. |
| `ADMIN_EMAILS` | Mailboxes allowed to manage shared distribution lists |
| `FRANKLYMAIL_ADMIN_EMAILS` | Mailboxes allowed to administer FranklyMail users (separate on purpose; see below) |

See [`.env.example`](.env.example) for all options. Keep `.env` private; it is excluded from Git and Docker builds. On shared mail providers, set `ALLOWED_EMAIL_DOMAINS` to prevent other customers from signing in.

For production, put an HTTPS reverse proxy in front of port **3001**, preserve the `Host` header, and configure `TRUSTED_PROXIES`. The included Compose file binds to localhost by default. Users sign in with their mailbox credentials.

### Behind a Cloudflare Tunnel

- Point the tunnel's ingress at `http://localhost:3001` (cloudflared on the host) or `http://peps-mail:3001` (cloudflared in a container on the same Docker network). Keep `PUBLISH_ADDRESS=127.0.0.1` so the port is reachable only through the tunnel.
- Leave `originRequest.httpHostHeader` unset: the WebSocket origin check compares the browser's `Origin` with the forwarded `Host`.
- `TRUSTED_PROXIES` must contain the address cloudflared connects from. The default `172.16.0.0/12` covers both setups above (Docker bridge). Cloudflare appends the real client IP as the last `X-Forwarded-For` hop, which is what the rate limiters use. If it is wrong, every visitor shares one rate-limit bucket. To check, enter a wrong password six times quickly until sign-in is rate-limited, then confirm a phone on mobile data can still reach the sign-in form and get a normal "invalid password" answer.
- Keep `ENVIRONMENT=production` (Secure cookies, HSTS, no open CORS) and enable **Always Use HTTPS** in Cloudflare.
- Don't add a "Cache Everything" rule covering `/api/*`. API and attachment responses are private.
- Optionally add a Cloudflare rate-limiting rule for `POST /api/auth/login` and the recovery endpoints as a second layer.
- Sign-in trusts the IMAP server's view of who a login name belongs to. If your IMAP server rewrites user names (for example lower-casing or stripping domains across several hosted domains), make sure two different allowed addresses can never authenticate as the same mailbox.

Persistent data lives in `./data`; back it up. To update after pulling changes, rerun `docker compose up -d --build`.

Login attempts are logged at INFO level under `auth_audit`, including attempts rejected by the rate limiter. Each event contains `client_ip` (the visitor resolved using `TRUSTED_PROXIES`), `peer_ip` (the direct connection, usually cloudflared), `outcome` and HTTP `status`. Credentials and cookies are not included. To follow these events, run `docker logs --since 10m -f peps-mail 2>&1 | grep '"target":"auth_audit"'` and sign in again. Existing connections are not logged retroactively.

Administrators listed in `FRANKLYMAIL_ADMIN_EMAILS` can open **Login security**, the shield icon after **Users**, when the FranklyMail integration is enabled. The page shows client/proxy IPs, attempt and failure counts, last outcomes, and active blocks. It supports searching, blocking an address for a chosen duration or indefinitely, and unblocking it immediately (also resetting its rate-limit quota). Your current IP cannot be manually blocked. IPv6 addresses share a /64 quota and block.

Login activity, bans, and the existing five-request burst limit (one request replenished every 12 seconds) persist in `DATA_DIR/shared.sqlite`. Blocks apply to new webmail sign-ins only; existing sessions and direct IMAP/SMTP connections stay active. Collection starts with this version; old logs are not imported. Inactive entries expire after 30 days or when displaced by newer entries beyond 10,000; active bans and quotas are retained. Admin block/unblock actions are logged under `auth_audit`.

For approximate country, region and city, enable Cloudflare's [Add visitor location headers managed transform](https://developers.cloudflare.com/rules/transform/managed-transforms/reference/). Location is accepted only through a configured trusted proxy with a matching `CF-Connecting-IP`. Missing location stays unknown; the app does not send IPs to a geolocation service.

## FranklyMail integration

This separate module is disabled by default. The standard mail client works without it.

1. Set `FRANKLYMAIL_ENABLED=true`, `FRANKLYMAIL_API_KEY` to a management key, and `FRANKLYMAIL_DOMAINS` to your managed domains.
2. For welcome/reset emails, set `FRANKLYMAIL_PUBLIC_URL` to the app’s public HTTPS URL, plus `FRANKLYMAIL_MAIL_FROM`, `FRANKLYMAIL_SMTP_USERNAME` and `FRANKLYMAIL_SMTP_PASSWORD`. Use an existing no-reply or admin mailbox. The module reuses the shared IMAP/SMTP servers; keep `TLS_ENABLED=true`.
3. Set `FRANKLYMAIL_ADMIN_EMAILS` to the few people trusted with user administration. This is deliberately separate from `ADMIN_EMAILS`: a FranklyMail admin can set any mailbox's recovery address and forwarding, which amounts to being able to take it over. Admins cannot change another FranklyMail admin's mailbox, every admin action is written to the log under the `audit` target, and mailbox owners (and the previous recovery address) are emailed when recovery or forwarding changes.
4. Sign in with an address listed in `FRANKLYMAIL_ADMIN_EMAILS` and open **Users** in the left bar (also linked from **Settings → Users**).

Admins can create a mailbox and register its owner’s personal email. The owner receives a one-time welcome link to choose a password, valid for **24 hours**. Password-reset links for existing mailboxes expire after **15 minutes**. Verify the personal address before entering it, since it grants password-reset access. Existing mailboxes can also receive reset links.

When creating a user, uncheck **Send invitation now** to prepare the mailbox without sending email. Later, open **Manage user → Send invitation** to send the welcome email to the saved personal address. The password link is generated when sending and remains valid for 24 hours. Mailboxes can also be prepared before email delivery is configured.

Personal/recovery addresses and pending invitations belong to this installation: they are stored in `DATA_DIR/integrations/franklymail.sqlite`, not in FranklyMail. Local development and a public deployment have separate mappings unless their data has been migrated. Preserve this database when moving the app; Git pulls and image rebuilds do not copy it. Forwarding rules, by contrast, are stored on FranklyMail and shared by both installations. A failed initial forwarding setup must be retried explicitly in **Manage user** by enabling forwarding and saving; deploying a fix does not automatically enable old requests.

The Users list shows forwarding status from FranklyMail: purple means enabled, gray means disabled, and a question mark means the status could not be determined. In **Manage user**, **Save** saves the personal address and forwarding changes without sending an invitation or password link. Those emails have separate buttons; security notices are still sent when applicable.

To transfer saved owners between installations, use **Users → Export JSON** on the source, then **Users → Import JSON** on the destination. Review the addresses and forwarding settings, then choose **Restore settings**. Version 2 includes personal addresses, initial welcome status and app-owned forwarding (enabled, destination, keep-copy) for existing, accessible mailboxes with a saved personal address (up to 1,000 users / 1 MB). Import adds missing personal addresses and preserves completed onboarding. It skips conflicting owners, unavailable mailboxes and other protected administrators. Forwarding is restored even when the personal address is already configured; disabled forwarding removes the app’s forwarding rule. Rules changed since the preview are skipped until reviewed again. External rules are preserved. Unreadable or externally managed forwarding is exported as `null`, with a notice in the app; it is left unchanged on import, as with version 1 files. Results distinguish personal-address imports from forwarding failures so you can retry after a fresh preview. No mailbox is created and no email is sent. Passwords, sessions, API keys, arbitrary server scripts and password-reset links are excluded. Keep the downloaded file private.

When creating a user, admins can optionally forward incoming mail to that personal address while keeping a copy in the club mailbox. The first webmail sign-in shows the current forwarding status, a control to turn it off, and a link to phone/computer setup. Dismissal is saved per mailbox. Users can change their own forwarding later in **Settings → Automatic forwarding**. If initial forwarding cannot be confirmed, the mailbox is still created, the invitation follows the selected send option, and the admin sees a warning to check the user’s settings.

The distribution-list **Share with** picker suggests current club mailbox accounts, including users who have not signed in yet. Only list administrators can read this directory; it excludes personal recovery addresses and domains outside the configured club domains. Without FranklyMail, suggestions use accounts that have signed in to this server.

Admins can delete a user from **Users → Manage user → Delete user**, after typing the address to confirm. FranklyMail takes the address out of service and retains its mail.

Users can change their own password in **Settings → Change password** by confirming their current password. They must sign in again afterwards and update their other mail apps.

Forwarding runs on **FranklyMail’s server**, so it continues when this app is offline. Existing server rules are preserved and may affect delivery; avoid editing rules in multiple clients at once. Run one app instance for this integration.

Welcome/reset emails include styled HTML with a button and visible URL, plus plain text. Edit the [bundled templates](backend/src/integrations/franklymail/templates/), or mount custom files and set their `FRANKLYMAIL_*_TEMPLATE_PATH` options in `.env`. Keep `{{link}}` in each template; `{{mailbox}}` inserts the mailbox address.

Bundled emails use the club’s purple colors and **Mail · PEPS VBC** branding. Subjects, HTML and plain text follow the language selected in the UI by the person requesting the email (French or English); requests without a supported language default to French. Custom template files are used as written in either language. To preview all bundled emails locally, run `cargo test export_email_previews -- --ignored` in `backend/` and open the files in `backend/target/email-previews/`.

## Development

For local HTTP testing with Docker:

```bash
./dev.sh
```

Open **http://localhost:3001**. This uses your `.env` and `./data`; rerun the script after changes.

For source development, use Node 22, Bun and Rust. Direct backend runs require configuration exported into the environment.

```bash
# Frontend dependencies and checks
(cd frontend && bun install && bun run lint && bun run test && bun run build)

# Backend checks
(cd backend && cargo test && cargo clippy -- -D warnings)
```

Branding: [name and logo](frontend/src/lib/brand.ts) · [colours](frontend/src/app/globals.css).
