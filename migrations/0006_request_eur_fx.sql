CREATE TABLE request_eur_fx (
  request TEXT PRIMARY KEY REFERENCES reservations(request),
  eur_per_usd REAL NOT NULL CHECK(eur_per_usd>0),
  micro_eur INTEGER NOT NULL CHECK(micro_eur>=0)
) STRICT;
