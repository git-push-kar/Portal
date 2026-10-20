PRAGMA foreign_keys = ON;

CREATE TABLE identity (
  id              INTEGER PRIMARY KEY CHECK (id = 1),
  dev_id          BLOB NOT NULL,
  nickname        TEXT NOT NULL,
  platform        TEXT NOT NULL,
  static_pub      BLOB NOT NULL,
  key_ref         TEXT NOT NULL,
  created_at      INTEGER NOT NULL
);

CREATE TABLE peer (
  dev_id          BLOB PRIMARY KEY,
  nickname        TEXT NOT NULL,
  platform        TEXT NOT NULL,
  static_pub      BLOB NOT NULL,
  mailbox_id      BLOB NOT NULL,
  mailbox_key_ref TEXT NOT NULL,
  fcm_token_enc   BLOB,
  paired_at       INTEGER NOT NULL,
  last_seen_at    INTEGER,
  last_path       TEXT,
  revoked_at      INTEGER
);

CREATE TABLE peer_policy (
  dev_id              BLOB PRIMARY KEY REFERENCES peer(dev_id) ON DELETE CASCADE,
  auto_accept_in      INTEGER NOT NULL DEFAULT 1,
  auto_accept_out     INTEGER NOT NULL DEFAULT 1,
  auto_open_safe      INTEGER NOT NULL DEFAULT 1,
  confirm_risky       INTEGER NOT NULL DEFAULT 1,
  max_metered_bytes   INTEGER NOT NULL DEFAULT 20971520,
  quiet_mode          INTEGER NOT NULL DEFAULT 0,
  scope_clipboard     INTEGER NOT NULL DEFAULT 0,
  scope_notifications INTEGER NOT NULL DEFAULT 0,
  scope_remote_input  INTEGER NOT NULL DEFAULT 0,
  scope_photo_backup  INTEGER NOT NULL DEFAULT 0,
  allowed_paths       TEXT NOT NULL DEFAULT 'lan,hotspot,wfd,webrtc,relay,ble'
);

CREATE TABLE transfer (
  xfer_id         BLOB PRIMARY KEY,
  peer_dev_id     BLOB NOT NULL REFERENCES peer(dev_id),
  direction       TEXT NOT NULL CHECK (direction IN ('in','out')),
  state           TEXT NOT NULL CHECK (state IN
                   ('queued','offered','active','paused','done','failed','cancelled','rejected')),
  total_bytes     INTEGER NOT NULL,
  done_bytes      INTEGER NOT NULL DEFAULT 0,
  dest_zone       TEXT NOT NULL DEFAULT 'open',
  path_used       TEXT,
  started_at      INTEGER NOT NULL,
  finished_at     INTEGER,
  error           TEXT
);
CREATE INDEX idx_transfer_peer_time ON transfer(peer_dev_id, started_at DESC);

CREATE TABLE item (
  item_id         BLOB PRIMARY KEY,
  xfer_id         BLOB NOT NULL REFERENCES transfer(xfer_id) ON DELETE CASCADE,
  kind            TEXT NOT NULL,
  name            TEXT NOT NULL,
  rel_path        TEXT,
  size            INTEGER NOT NULL,
  mime            TEXT,
  blake3          BLOB,
  chunk_size      INTEGER NOT NULL,
  local_path      TEXT,
  verified        INTEGER NOT NULL DEFAULT 0,
  handled         TEXT,
  text_preview    TEXT
);

CREATE TABLE chunk_state (
  item_id         BLOB NOT NULL REFERENCES item(item_id) ON DELETE CASCADE,
  bitmap          BLOB NOT NULL,
  updated_at      INTEGER NOT NULL,
  PRIMARY KEY (item_id)
);

CREATE TABLE clip_history (
  id              INTEGER PRIMARY KEY AUTOINCREMENT,
  origin          TEXT NOT NULL,
  kind            TEXT NOT NULL,
  content         BLOB NOT NULL,
  created_at      INTEGER NOT NULL,
  pinned          INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE handler (
  handler_id      TEXT PRIMARY KEY,
  kind_filter     TEXT NOT NULL,
  zone            TEXT NOT NULL,
  enabled         INTEGER NOT NULL DEFAULT 1,
  config_json     TEXT NOT NULL DEFAULT '{}',
  trusted         INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE rule (
  rule_id         INTEGER PRIMARY KEY AUTOINCREMENT,
  name            TEXT NOT NULL,
  enabled         INTEGER NOT NULL DEFAULT 1,
  match_json      TEXT NOT NULL,
  action_json     TEXT NOT NULL,
  priority        INTEGER NOT NULL DEFAULT 100
);

CREATE TABLE setting (
  key             TEXT PRIMARY KEY,
  value           TEXT NOT NULL
);

CREATE TABLE audit_log (
  id              INTEGER PRIMARY KEY AUTOINCREMENT,
  ts              INTEGER NOT NULL,
  event           TEXT NOT NULL,
  peer_dev_id     BLOB,
  detail          TEXT
);

CREATE VIRTUAL TABLE item_fts USING fts5(name, text_preview, content='item', content_rowid='rowid');

CREATE TRIGGER item_fts_insert AFTER INSERT ON item BEGIN
  INSERT INTO item_fts(rowid, name, text_preview) VALUES (new.rowid, new.name, new.text_preview);
END;

CREATE TRIGGER item_fts_delete AFTER DELETE ON item BEGIN
  INSERT INTO item_fts(item_fts, rowid, name, text_preview) VALUES ('delete', old.rowid, old.name, old.text_preview);
END;

CREATE TRIGGER item_fts_update AFTER UPDATE ON item BEGIN
  INSERT INTO item_fts(item_fts, rowid, name, text_preview) VALUES ('delete', old.rowid, old.name, old.text_preview);
  INSERT INTO item_fts(rowid, name, text_preview) VALUES (new.rowid, new.name, new.text_preview);
END;
