# Kiku Cloud Sync (Self-Hosted Cloudflare Worker)

Self-hosted sync backend for **Kiku**, running on **Cloudflare Workers + D1** (up to **5 GB free**, no credit card or R2 subscription required).

## How It Works

- Your notes stay real local files on your computer.
- The Worker (`cloud/api/`) stores hashed file blobs and metadata inside **Cloudflare D1** and authenticates requests using your own **`SYNC_TOKEN`** secret.
- Unchanged files are matched by content hash and automatically skipped during sync.
- The D1 schema migrates automatically on the Worker's first request—no manual CLI setup required.

## 1-Click Deploy

1. Click **[Deploy to Cloudflare](https://deploy.workers.cloudflare.com/?url=https://github.com/iad1tya/Kiku/tree/main/cloud)**, sign in to your free Cloudflare account, and authorize GitHub.
2. Cloudflare will automatically create the D1 database and deploy your `kiku-sync` Worker.

## Finding Your Worker URL & Setting `SYNC_TOKEN`

Whether you just deployed or already deployed earlier:

1. Open [dash.cloudflare.com](https://dash.cloudflare.com) › **Workers & Pages** › click your **`kiku-sync`** Worker.
2. Copy your Worker URL from **Overview** (or **Settings › Domains & Routes**, e.g. `https://kiku-sync.yourname.workers.dev`).
3. Open **Settings › Variables and Secrets** and add (or view) a secret named **`SYNC_TOKEN`** with any password you choose.
4. In Kiku, open **Settings › Sync**, paste your Worker URL and `SYNC_TOKEN`, then toggle folders on or click **Restore** / **Manage Storage**.

## Directory Structure

| Directory | Purpose |
|---|---|
| `shared/` | Protocol contract shared with `crates/core/src/remote/cloud/` (`protocol.json`, `objects.ts`, `api.ts`). |
| `api/` | Cloudflare Worker (`index.ts`, `auth.ts`, `ops.ts`), Durable Objects (`Account`, `Library`), and D1 blob storage. |
| `migrations/` | D1 SQL schema migrations (also auto-applied on Worker startup). |
| `web/` | Optional web companion Worker. |
| `test/` | Vitest suite running inside `workerd`. |
