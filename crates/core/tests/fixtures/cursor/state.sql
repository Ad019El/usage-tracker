-- Minimal copy of Cursor's globalStorage/state.vscdb schema with fake values.
CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB);
INSERT INTO ItemTable VALUES ('cursorAuth/accessToken', 'eyJhbGciOiJub25lIn0.eyJzdWIiOiJhdXRoMHx1c2VyXzAxRklYVFVSRSIsImV4cCI6NDEwMjQ0NDgwMH0.fixture-signature');
INSERT INTO ItemTable VALUES ('cursorAuth/refreshToken', 'fixture-refresh');
INSERT INTO ItemTable VALUES ('cursorAuth/cachedEmail', 'dev@example.com');
INSERT INTO ItemTable VALUES ('cursorAuth/stripeMembershipType', 'pro');
INSERT INTO ItemTable VALUES ('workbench.editor.history', '["/home/dev/secret.rs"]');
