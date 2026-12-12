CREATE TABLE request_apps (
  request TEXT PRIMARY KEY REFERENCES reservations(request),
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 128)
) STRICT;
