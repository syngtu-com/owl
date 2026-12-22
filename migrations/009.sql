-- Unsubmitted automatic writes must match the original policy and tool versions.
ALTER TABLE provider_queue ADD COLUMN policy_revision TEXT;
DELETE FROM provider_queue WHERE automatic=1 AND run IN (
    SELECT id FROM task_runs WHERE state NOT IN ('submitting','uncertain')
);
PRAGMA user_version = 9;
