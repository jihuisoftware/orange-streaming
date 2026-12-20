INSERT INTO os_usage_generations
    (schedule,generation,sequence,programme_frames,model_calls,outputs,sealed,gpu_engine_ms,gpu_sample_ms)
SELECT $1,$2,$3,$4,$5,$6::text::jsonb,$7,$8,$9
WHERE EXISTS (
    SELECT 1 FROM os_show_rates r JOIN os_schedules s ON s.id=r.schedule
    JOIN os_playout_runs run ON run.schedule=s.id AND run.generation=s.attempts
    WHERE r.schedule=$1 AND s.attempts=$2 AND run.ended IS NULL
        AND r.output_count=(SELECT count(*) FROM jsonb_object_keys($6::text::jsonb))
        AND $3::bigint>=0 AND $4::bigint>=0 AND $5::bigint>=0
        AND $9::bigint>=0 AND coalesce($8::bigint,0)>=0
        AND ($8::bigint IS NULL)=($9::bigint=0)
        AND NOT EXISTS (SELECT 1 FROM jsonb_each($6::text::jsonb) AS item(k,v)
            WHERE NOT coalesce((v->'frames')>='0'::jsonb AND (v->'bytes')>='0'::jsonb
                           AND (v->'retries')>='0'::jsonb AND jsonb_typeof(v->'frames')='number'
                           AND jsonb_typeof(v->'bytes')='number' AND jsonb_typeof(v->'retries')='number',false))
)
ON CONFLICT(schedule,generation) DO UPDATE SET
    sequence=excluded.sequence, programme_frames=excluded.programme_frames, model_calls=excluded.model_calls,
    outputs=excluded.outputs, sealed=excluded.sealed, seen=clock_timestamp(),
    gpu_engine_ms=excluded.gpu_engine_ms, gpu_sample_ms=excluded.gpu_sample_ms
WHERE NOT os_usage_generations.sealed
  AND excluded.programme_frames>=os_usage_generations.programme_frames
  AND excluded.model_calls>=os_usage_generations.model_calls
  AND excluded.gpu_sample_ms>=os_usage_generations.gpu_sample_ms
  AND (os_usage_generations.gpu_engine_ms IS NULL OR excluded.gpu_engine_ms>=os_usage_generations.gpu_engine_ms)
  AND NOT EXISTS (
      SELECT 1 FROM jsonb_each(os_usage_generations.outputs) AS prior(k,v)
      WHERE NOT (excluded.outputs ? k)
         OR excluded.outputs->k->'frames'<v->'frames'
         OR excluded.outputs->k->'bytes'<v->'bytes'
         OR excluded.outputs->k->'retries'<v->'retries'
  )
  AND (excluded.sequence>os_usage_generations.sequence OR
      (excluded.sequence=os_usage_generations.sequence AND excluded.sealed AND
       excluded.outputs=os_usage_generations.outputs AND excluded.programme_frames=os_usage_generations.programme_frames AND
       excluded.model_calls=os_usage_generations.model_calls AND
       excluded.gpu_engine_ms IS NOT DISTINCT FROM os_usage_generations.gpu_engine_ms AND
       excluded.gpu_sample_ms=os_usage_generations.gpu_sample_ms))
