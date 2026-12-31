// Verify the disposable 25 fps Pet Street rehearsal, with the three
// programme sample indices reported by prepared_poll_collection_drives_two_reviewed_rounds.
import { strict as assert } from "node:assert";
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

const [folder, ...args] = process.argv.slice(2);
const samples = args.map(Number);
assert.equal(samples.length, 3, "expected two question starts and the result start");
const starts = samples.map(s => s / 1920);
assert.ok(starts.every((n, i) => Number.isSafeInteger(n) && n >= 16 && (!i || n > starts[i - 1] + 10)));
const files = readdirSync(folder);
const one = ext => {
    const matches = files.filter(name => name.endsWith(ext));
    assert.equal(matches.length, 1, "expected one " + ext);
    return join(folder, matches[0]);
};
const path = one(".orange-polls");
assert.ok(statSync(path).size <= 65536);
const imported = JSON.parse(readFileSync(path, "utf8"));
const example = JSON.parse(readFileSync(new URL("../../assets/templates/PetStreet.orange-polls", import.meta.url), "utf8"));
const [first, middle, last] = example.questions;
assert.deepEqual(imported, {version: 1, questions: [first, last, middle]});

const movie = one(".mp4");
const ffmpeg = join(process.env.FFMPEG_BIN || "", "ffmpeg" + (process.platform === "win32" ? ".exe" : ""));
const pixels = execFileSync(ffmpeg, ["-nostdin", "-v", "error", "-xerror", "-i", movie, "-an",
    "-vf", "scale=320:180:flags=area", "-fps_mode", "passthrough", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"],
    {windowsHide: true, maxBuffer: 128 * 1024 * 1024});
const stride = 320 * 180 * 3;
const frames = pixels.length / stride;
assert.ok(Number.isInteger(frames) && starts[2] + 10 < frames);

// The camera stays on one static shot while the editor previews two other
// scenes. Compare the upper and lower regions with an early, unmarked frame.
function changes(frame, from, to) {
    let changed = 0;
    for (let i = from * 960; i < to * 960; i += 3) {
        let error = 0;
        for (let c = 0; c < 3; c++)
            error += Math.abs(pixels[9 * stride + i + c] - pixels[frame * stride + i + c]);
        if (error > 110) changed++;
    }
    return changed;
}

const regions = starts.map((n, index) => {
    const at = n + 8;
    const upper = changes(at, 0, 85);
    const lower = changes(at, 85, 180);
    assert.ok(index === 2 ? upper > 2500 && lower < 100 : lower > 2500 && upper < 100,
        "unexpected graphic region or a different programme shot");
    return {at, upper, lower};
});
const unmarked = changes(starts[0] - 3, 0, 180);
assert.ok(unmarked < 100, "graphic visible before first approval");
console.log(JSON.stringify({frames, samples, regions, unmarked, reopened_order: [1, 3, 2]}));
