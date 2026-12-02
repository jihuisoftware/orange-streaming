INSERT INTO os_usage_generations
    (schedule,generation,sequence,programme_frames,model_calls,outputs,sealed,gpu_engine_ms,gpu_sample_ms)
SELECT $1,$2,$3,$4,$5,$6::text::jsonb,$7,$8,$9
WHERE EXISTS (
    SELECT 1 FROM os_show_rates r JOIN os_schedules s ON s.id=r.schedule
    WHERE r.schedule=$1 AND s.attempts=$2
)
ON CONFLICT(schedule,generation) DO UPDATE SET
    sequence=excluded.sequence, programme_frames=excluded.programme_frames, model_calls=excluded.model_calls,
    outputs=excluded.outputs, sealed=excluded.sealed, seen=clock_timestamp(),
    gpu_engine_ms=excluded.gpu_engine_ms, gpu_sample_ms=excluded.gpu_sample_ms
WHERE NOT os_usage_generations.sealed
  AND excluded.programme_frames>=os_usage_generations.programme_frames
  AND excluded.model_calls>=os_usage_generations.model_calls
  AND (excluded.sequence>os_usage_generations.sequence OR
      (excluded.sequence=os_usage_generations.sequence AND excluded.sealed AND
       excluded.outputs=os_usage_generations.outputs AND excluded.programme_frames=os_usage_generations.programme_frames AND
       excluded.model_calls=os_usage_generations.model_calls))
