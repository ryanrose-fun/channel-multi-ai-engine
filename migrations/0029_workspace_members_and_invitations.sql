-- Account identities are existing Channel members. Workspace membership grants
-- only the selected workspace and one of three non-owner roles.
CREATE TABLE workspace_members (
  workspace_agency TEXT NOT NULL REFERENCES wallets(agency) ON DELETE CASCADE,
  member_agency TEXT NOT NULL REFERENCES members(agency) ON DELETE CASCADE,
  role TEXT NOT NULL CHECK(role IN ('admin','member','billing')),
  added_by TEXT NOT NULL REFERENCES members(agency),
  added_at INTEGER NOT NULL DEFAULT(unixepoch()),
  PRIMARY KEY(workspace_agency,member_agency),
  CHECK(workspace_agency <> member_agency)
) STRICT;

CREATE INDEX workspace_members_by_member
  ON workspace_members(member_agency,workspace_agency);

CREATE TABLE workspace_invitations (
  token_digest TEXT PRIMARY KEY NOT NULL,
  workspace_agency TEXT NOT NULL REFERENCES wallets(agency) ON DELETE CASCADE,
  email TEXT NOT NULL,
  role TEXT NOT NULL CHECK(role IN ('admin','member','billing')),
  invited_by TEXT NOT NULL REFERENCES members(agency),
  expires_at INTEGER NOT NULL,
  accepted_at INTEGER,
  created_at INTEGER NOT NULL DEFAULT(unixepoch()),
  CHECK(expires_at > created_at)
) STRICT;

CREATE UNIQUE INDEX workspace_invitations_pending_email
  ON workspace_invitations(workspace_agency,email) WHERE accepted_at IS NULL;

-- Workspace members may select any workspace they belong to. The application
-- still checks ownership/membership on every use of the selection.
ALTER TABLE workspace_selection RENAME TO workspace_selection_owner_only;
CREATE TABLE workspace_selection (
  session TEXT PRIMARY KEY REFERENCES sessions(digest) ON DELETE CASCADE,
  agency TEXT NOT NULL REFERENCES wallets(agency)
) STRICT;
INSERT INTO workspace_selection(session,agency)
  SELECT session,agency FROM workspace_selection_owner_only;
DROP TABLE workspace_selection_owner_only;

CREATE TRIGGER clear_removed_workspace_member_sessions
AFTER DELETE ON workspace_members
BEGIN
  DELETE FROM workspace_selection
  WHERE agency=OLD.workspace_agency
    AND session IN (SELECT digest FROM sessions WHERE agency=OLD.member_agency);
END;
