// An encoder can repeat a complete closed GOP byte for byte. Use the
// observed publisher origin to disambiguate repeated sequences while
// retaining the timestamp and packet checks for both tracks.
import assert from "node:assert/strict";

export function match(source, received, origin, compareVideo = true) {
    assert.ok(Number.isSafeInteger(origin) && origin >= 0, "missing publisher origin");
    function offset(left, right, timestamp, tolerance) {
        assert.ok(right.length > 0, "empty downstream track");
        const first = left.findIndex((p, i) => i + right.length <= left.length &&
            Math.abs(timestamp(p) - origin) <= tolerance &&
            right.every((r, n) => typeof r.data_hash === "string" && r.data_hash === left[i+n].data_hash));
        assert.ok(first >= 0, "downstream packet sequence missing at publisher origin");
        return first;
    }
    const audioAt = p => Math.round(1000 * (p.dts_time - received.audio[0].dts_time));
    const firstAudio = offset(source.audio, received.audio, audioAt, 2);
    const result = {matched_audio: received.audio.length, first_audio: firstAudio,
        audio_origin_ms: audioAt(source.audio[firstAudio])};
    // A portrait receiver has its own video encoder. Compare its audio
    // with the recording but never attribute landscape packets to it.
    if (compareVideo) {
        const videoAt = p => Math.round(1000 * p.pts_time);
        const firstVideo = offset(source.video, received.video, videoAt, 1);
        Object.assign(result, {matched_video: received.video.length, first_video: firstVideo,
            video_origin_ms: videoAt(source.video[firstVideo])});
    }
    return result;
}
