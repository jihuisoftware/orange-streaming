//! Cumulative worker telemetry. Invalid readings must not replace a checkpoint
//! or affect delivery of independent playback commands and heartbeats.
use orange_program::usage::Sample;
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone, Default)]
pub(super) struct Feed {
    pub sample: Option<Arc<Sample>>,
    pub rejected: i64,
    pub issue: Option<&'static str>,
}

impl Feed {
    pub async fn persist(
        &self,
        tx: &tokio_postgres::Transaction<'_>,
        show: i64,
        generation: i32,
    ) -> Result<(), tokio_postgres::Error> {
        if self.rejected > 0 {
            tx.execute(
                include_str!("../usage_warning.sql"),
                &[&show, &generation, &self.rejected, &self.issue],
            )
            .await?;
        }
        if let Some(sample) = self.sample.as_deref() {
            crate::billing::record(tx, show, generation, sample).await?;
        }
        Ok(())
    }
    pub fn receive(&mut self, raw: &Value, expected: &[String]) {
        if let Err(reason) = self.accept(raw, expected) {
            self.rejected = self.rejected.saturating_add(1);
            self.issue = Some(reason);
        }
    }

    fn accept(&mut self, raw: &Value, expected: &[String]) -> Result<(), &'static str> {
        let sample: Sample = serde_json::from_value(raw.clone()).map_err(|_| "malformed")?;
        if expected.is_empty()
            || expected.len() != sample.outputs.len()
            || !expected.iter().all(|id| sample.outputs.contains_key(id))
        {
            return Err("destinations");
        }
        if sample.programme_frames < 0
            || sample.model_calls < 0
            || sample.sequence < 0
            || sample.gpu_sample_ms < 0
            || sample.gpu_engine_ms.is_some_and(|v| v < 0)
            || (sample.gpu_sample_ms > 0) != sample.gpu_engine_ms.is_some()
        {
            return Err("invalid_count");
        }
        let mut sends = 0i128;
        let mut operations = i128::from(sample.model_calls);
        let mut bytes = 0i128;
        for output in sample.outputs.values() {
            if output.frames < 0 || output.retries < 0 || output.bytes < output.frames {
                return Err("invalid_count");
            }
            sends += i128::from(output.frames);
            operations += i128::from(output.retries);
            bytes += i128::from(output.bytes);
        }
        // Every successful video packet, retry and model dispatch advances
        // sequence. The same programme frame may reach multiple destinations.
        if i128::from(sample.programme_frames) > sends
            || sends + operations > i128::from(sample.sequence)
            || sends * 40 > i128::from(i64::MAX)
            || bytes > i128::from(i64::MAX)
        {
            return Err("invalid_count");
        }
        if let Some(previous) = self.sample.as_deref() {
            if &sample == previous {
                return Ok(());
            }
            if previous.sealed {
                return Err("after_seal");
            }
            if sample.sequence < previous.sequence {
                return Err("stale_sequence");
            }
            if sample.programme_frames < previous.programme_frames
                || sample.model_calls < previous.model_calls
                || sample.gpu_sample_ms < previous.gpu_sample_ms
                || sample.gpu_engine_ms < previous.gpu_engine_ms
                || previous.outputs.iter().any(|(id, old)| {
                    sample.outputs.get(id).is_none_or(|new| {
                        new.frames < old.frames
                            || new.bytes < old.bytes
                            || new.retries < old.retries
                    })
                })
            {
                return Err("counter_regression");
            }
            if sample.sequence == previous.sequence {
                let mut sealed = previous.clone();
                sealed.sealed = true;
                if sample != sealed {
                    return Err("sequence_conflict");
                }
            }
        }
        self.sample = Some(Arc::new(sample));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn record() -> Value {
        json!({"sequence":100,"programme_frames":25,"model_calls":1,"sealed":false,
            "outputs":{"a":{"frames":25,"bytes":1000,"retries":1},"b":{"frames":20,"bytes":900,"retries":2}},
            "gpu_engine_ms":500,"gpu_sample_ms":1000})
    }
    fn send(feed: &mut Feed, value: &Value) {
        feed.receive(value, &["a".into(), "b".into()]);
    }

    #[test]
    fn rejects_wrong_route_and_invalid_initial_values_without_poisoning_the_meter() {
        let mut f = Feed::default();
        send(&mut f, &Value::Null);
        let mut wrong = record();
        let other = wrong["outputs"]
            .as_object_mut()
            .unwrap()
            .remove("a")
            .unwrap();
        wrong["outputs"]["other"] = other;
        send(&mut f, &wrong);
        assert_eq!(f.issue, Some("destinations"));
        for (path, value) in [
            ("/outputs/a/retries", -1),
            ("/outputs/a/bytes", -1),
            ("/model_calls", -1),
            ("/gpu_engine_ms", -1),
            ("/programme_frames", 99),
            ("/sequence", 1),
            ("/outputs/b/bytes", i64::MAX),
        ] {
            let mut bad = record();
            *bad.pointer_mut(path).unwrap() = json!(value);
            send(&mut f, &bad);
            assert!(f.sample.is_none(), "{path}");
        }
        send(&mut f, &record());
        assert_eq!(f.rejected, 9);
        assert!(f.sample.is_some());
    }

    #[test]
    fn cumulative_counters_can_only_advance_and_an_identical_final_seal_is_idempotent() {
        let mut f = Feed::default();
        let base = record();
        send(&mut f, &base);
        send(&mut f, &base);
        assert_eq!(f.rejected, 0);
        for path in [
            "/programme_frames",
            "/model_calls",
            "/outputs/a/frames",
            "/outputs/b/bytes",
            "/outputs/b/retries",
            "/gpu_engine_ms",
            "/gpu_sample_ms",
        ] {
            let mut bad = base.clone();
            bad["sequence"] = json!(101);
            let n = bad.pointer(path).unwrap().as_i64().unwrap();
            *bad.pointer_mut(path).unwrap() = json!(n - 1);
            send(&mut f, &bad);
            assert_eq!(f.issue, Some("counter_regression"), "{path}");
        }
        let mut conflict = base.clone();
        conflict["sealed"] = json!(true);
        conflict["gpu_engine_ms"] = json!(501);
        send(&mut f, &conflict);
        assert_eq!(f.issue, Some("sequence_conflict"));
        assert_eq!(f.sample.as_ref().unwrap().gpu_engine_ms, Some(500));
        let mut next = base.clone();
        next["sequence"] = json!(101);
        next["outputs"]["a"]["bytes"] = json!(1010);
        send(&mut f, &next);
        send(&mut f, &base);
        assert_eq!(f.issue, Some("stale_sequence"));
        next["sealed"] = json!(true);
        send(&mut f, &next);
        send(&mut f, &next);
        assert_eq!(f.rejected, 9);
        send(&mut f, &base);
        assert_eq!(f.issue, Some("after_seal"));
        assert!(f.sample.as_ref().unwrap().sealed);
        assert_eq!(f.sample.as_ref().unwrap().outputs["a"].bytes, 1010);
    }
}
