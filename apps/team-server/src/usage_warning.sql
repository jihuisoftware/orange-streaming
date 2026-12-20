-- The supervisor reports a cumulative count. Heartbeat retries must never
-- count the same rejected reading twice or update a retired generation.
UPDATE os_playout_runs r SET usage_rejected=$3, usage_issue=$4
WHERE r.schedule=$1 AND r.generation=$2 AND r.ended IS NULL
  AND (r.usage_rejected IS NULL OR r.usage_rejected<$3)
  AND EXISTS (SELECT 1 FROM os_schedules s WHERE s.id=r.schedule AND s.attempts=r.generation)
