-- SFTP access per server (see src/sftp.rs). `sftp_port` is the host port of
-- the server's SFTP container, 0 while SFTP is off; `sftp_password` is the
-- generated password shown to people who may edit the server's files.
ALTER TABLE servers ADD COLUMN sftp_port INTEGER NOT NULL DEFAULT 0;
ALTER TABLE servers ADD COLUMN sftp_password TEXT NOT NULL DEFAULT '';
