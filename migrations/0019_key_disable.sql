ALTER TABLE channel_keys ADD COLUMN disabled INTEGER NOT NULL DEFAULT 0
  CHECK(disabled IN (0,1));
