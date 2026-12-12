CREATE TABLE routing_decisions (
  request TEXT PRIMARY KEY REFERENCES reservations(request),
  attempts TEXT NOT NULL CHECK(json_valid(attempts))
) STRICT;
