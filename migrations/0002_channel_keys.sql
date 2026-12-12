CREATE TABLE channel_keys (
  digest TEXT PRIMARY KEY NOT NULL,
  agency TEXT NOT NULL REFERENCES wallets(agency),
  client TEXT,
  FOREIGN KEY (agency,client) REFERENCES clients(agency,client)
) STRICT;
CREATE INDEX channel_keys_by_owner ON channel_keys(agency,client);
