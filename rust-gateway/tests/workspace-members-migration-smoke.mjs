import assert from 'node:assert/strict';
import {DatabaseSync} from 'node:sqlite';
import {readFileSync, readdirSync} from 'node:fs';

const db = new DatabaseSync(':memory:');
for (const file of readdirSync(new URL('../../migrations/', import.meta.url)).filter(name => name.endsWith('.sql')).sort()) {
  db.exec(readFileSync(new URL(`../../migrations/${file}`, import.meta.url), 'utf8'));
}

db.exec(`
  INSERT INTO wallets(agency) VALUES ('owner'), ('member'), ('other'), ('invitee'), ('team');
  INSERT INTO members(email,agency,salt,verifier) VALUES
    ('owner@example.test','owner','s','v'),
    ('member@example.test','member','s','v'),
    ('other@example.test','other','s','v'),
    ('new@example.test','invitee','s','v');
  INSERT INTO account_workspaces(agency,account,name) VALUES ('team','owner','Team');
  INSERT INTO sessions(digest,agency,expires) VALUES ('member-session','member',unixepoch()+600);
`);

const member = db.prepare(`INSERT INTO workspace_members(workspace_agency,member_agency,role,added_by)
  VALUES ('team','member','admin','owner')`);
member.run();
assert.equal(db.prepare(`SELECT role FROM workspace_members WHERE workspace_agency='team' AND member_agency='member'`).get().role, 'admin');
assert.throws(() => db.prepare(`INSERT INTO workspace_members(workspace_agency,member_agency,role,added_by)
  VALUES ('team','other','owner','owner')`).run(), /CHECK constraint failed/);
assert.throws(() => member.run(), /UNIQUE constraint failed/);
console.log('PASS workspace member role constraint and duplicate protection');

db.prepare(`INSERT INTO workspace_invitations(token_digest,workspace_agency,email,role,invited_by,expires_at)
  VALUES ('token-1','team','new@example.test','member','owner',unixepoch()+3600)`).run();
assert.throws(() => db.prepare(`INSERT INTO workspace_invitations(token_digest,workspace_agency,email,role,invited_by,expires_at)
  VALUES ('token-2','team','new@example.test','billing','owner',unixepoch()+3600)`).run(), /UNIQUE constraint failed/);
assert.throws(() => db.prepare(`INSERT INTO workspace_invitations(token_digest,workspace_agency,email,role,invited_by,expires_at)
  VALUES ('token-3','team','bad@example.test','owner','owner',unixepoch()+3600)`).run(), /CHECK constraint failed/);
console.log('PASS invitation role constraint and one pending invite per workspace/email');

const insertAccepted = db.prepare(`INSERT INTO workspace_members(workspace_agency,member_agency,role,added_by)
  SELECT workspace_agency,?,role,invited_by FROM workspace_invitations
  WHERE token_digest=? AND email=? AND accepted_at IS NULL AND expires_at>unixepoch()`);
const markAccepted = db.prepare(`UPDATE workspace_invitations SET accepted_at=unixepoch()
  WHERE token_digest=? AND accepted_at IS NULL AND expires_at>unixepoch() AND changes()=1`);
insertAccepted.run('invitee', 'token-1', 'wrong@example.test');
assert.equal(markAccepted.run('token-1').changes, 0);
assert.equal(db.prepare(`SELECT COUNT(*) AS count FROM workspace_members WHERE member_agency='invitee'`).get().count, 0);
insertAccepted.run('invitee', 'token-1', 'new@example.test');
assert.equal(markAccepted.run('token-1').changes, 1);
assert.equal(db.prepare(`SELECT role FROM workspace_members WHERE workspace_agency='team' AND member_agency='invitee'`).get().role, 'member');
console.log('PASS email-bound invitation acceptance creates the assigned role exactly once');

db.prepare('INSERT INTO workspace_selection(session,agency) VALUES (?,?)').run('member-session', 'team');
assert.equal(db.prepare('SELECT agency FROM workspace_selection WHERE session=?').get('member-session').agency, 'team');
const selectedRole = db.prepare(`SELECT s.agency,wm.role FROM workspace_selection s
  JOIN sessions session ON session.digest=s.session
  JOIN workspace_members wm ON wm.workspace_agency=s.agency AND wm.member_agency=session.agency
  WHERE s.session=?`).get('member-session');
assert.deepEqual({...selectedRole}, {agency:'team',role:'admin'});
console.log("PASS session workspace selection resolves the member's assigned role");

const visible = db.prepare(`WITH visible AS (
  SELECT agency,'Default Workspace' name,email,'owner' role FROM members WHERE agency=?
  UNION ALL SELECT agency,name,NULL,'owner' FROM account_workspaces WHERE account=?
  UNION ALL SELECT wm.workspace_agency,COALESCE(w.name,owner.email,'Workspace'),member.email,wm.role
    FROM workspace_members wm JOIN members member ON member.agency=wm.member_agency
    LEFT JOIN account_workspaces w ON w.agency=wm.workspace_agency
    LEFT JOIN members owner ON owner.agency=wm.workspace_agency WHERE wm.member_agency=?
) SELECT agency,role FROM visible WHERE agency=?`).all('member','member','member','team');
assert.deepEqual(visible.map(row => ({agency:row.agency,role:row.role})), [{agency:'team',role:'admin'}]);
console.log('PASS workspace listing includes joined workspace without adding unrelated tenants');

db.prepare(`DELETE FROM workspace_members WHERE workspace_agency='team' AND member_agency='member'`).run();
assert.equal(db.prepare('SELECT COUNT(*) AS count FROM workspace_selection WHERE session=?').get('member-session').count, 0);
console.log('PASS removing a member clears that member\'s selected workspace session');
