-- Optional Cloudflare D1 Read Cache (SATURN_MASTER_PLAN v2.1)
-- Single source of truth for balances, stakes, SP, rewards, locks & .xlm records is ALWAYS Soroban RPC.

CREATE TABLE IF NOT EXISTS token_metadata_cache (
  token_id TEXT PRIMARY KEY,
  symbol TEXT NOT NULL,
  name TEXT NOT NULL,
  creator TEXT NOT NULL,
  metadata_uri TEXT NOT NULL,
  is_immutable INTEGER NOT NULL DEFAULT 0,
  is_strn INTEGER NOT NULL DEFAULT 0,
  graduated INTEGER NOT NULL DEFAULT 0,
  x_raised_stroops TEXT NOT NULL DEFAULT '0',
  blackhole_stroops TEXT NOT NULL DEFAULT '0',
  price_xlm REAL NOT NULL DEFAULT 0,
  change_24h_pct REAL NOT NULL DEFAULT 0,
  volume_24h_xlm REAL NOT NULL DEFAULT 0,
  spotlight_until INTEGER NOT NULL DEFAULT 0,
  updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS ohlcv_candles (
  token_id TEXT NOT NULL,
  interval_sec INTEGER NOT NULL,
  bucket_ts INTEGER NOT NULL,
  open REAL NOT NULL,
  high REAL NOT NULL,
  low REAL NOT NULL,
  close REAL NOT NULL,
  volume_xlm REAL NOT NULL,
  PRIMARY KEY (token_id, interval_sec, bucket_ts)
);

CREATE TABLE IF NOT EXISTS arweave_pins (
  sha256 TEXT PRIMARY KEY,
  tx_hash TEXT NOT NULL UNIQUE,
  arweave_uri TEXT NOT NULL,
  kind TEXT NOT NULL,
  size_bytes INTEGER NOT NULL,
  payer TEXT NOT NULL,
  pinned_at INTEGER NOT NULL
);
