-- In-app updates (ADR 0015), stage 2: what the safety net needs in the database.

-- A backup made by Madrasa itself right before it updates. It is waited for and checked;
-- an update only goes on when the check says "verified".
ALTER TABLE backup_runs DROP CONSTRAINT IF EXISTS backup_runs_trigger_check;
ALTER TABLE backup_runs ADD CONSTRAINT backup_runs_trigger_check
    CHECK (trigger IN ('manual', 'scheduled', 'pre_update'));

-- An update of the program, as asked for and as it ended, is written to the audit log.
ALTER TABLE audit_log DROP CONSTRAINT IF EXISTS audit_log_action_check;
ALTER TABLE audit_log ADD CONSTRAINT audit_log_action_check
    CHECK (action IN ('create', 'update', 'delete', 'login', 'login_failed', 'lockout', 'logout',
                      'backup', 'restore', 'backup_password_failed', 'late_fee', 'password_reset',
                      'report', 'program_update'));

-- Who may install an update: the principal and the administrators of schools that exist
-- already (new schools get it with their roles). In every edition.
INSERT INTO permissions (id, school_id, role_id, code, hlc)
SELECT gen_random_uuid(), r.school_id, r.id, 'updates.manage', '0000000000000-00000-000000000000'
FROM roles r
WHERE r.is_system AND r.deleted_at IS NULL AND r.code IN ('principal', 'admin')
ON CONFLICT (role_id, code) DO NOTHING;
