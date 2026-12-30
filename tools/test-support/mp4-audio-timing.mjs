// Independent check for the small generated MP4s used in recording review.
// Walk box boundaries, never search for a tag inside a compressed sample.
import assert from "node:assert/strict";
import { readFileSync, statSync } from "node:fs";

function boxes(bytes) {
    const result = [];
    for (let at = 0; at < bytes.length;) {
        assert.ok(at + 8 <= bytes.length);
        const size = bytes.readUInt32BE(at);
        assert.ok(size >= 8 && at + size <= bytes.length);
        result.push({ type: bytes.toString("ascii", at + 4, at + 8), data: bytes.subarray(at + 8, at + size) });
        at += size;
    }
    return result;
}
function one(list, type) {
    const selected = list.filter(box => box.type === type);
    assert.equal(selected.length, 1, type);
    return selected[0].data;
}

export function verifyAudioTiming(path, expectedPackets) {
    assert.ok(statSync(path).size <= 64 * 1024 * 1024);
    const top = boxes(readFileSync(path));
    const tracks = boxes(one(top, "moov")).filter(b => b.type === "trak");
    assert.equal(tracks.length, 2);
    const [picture, sound] = tracks.map(t => boxes(t.data));
    assert.ok(!picture.some(b => b.type === "edts"));
    const id = one(sound, "tkhd").readUInt32BE(12);
    assert.equal(id, 2);
    const edit = one(boxes(one(sound, "edts")), "elst");
    assert.equal(edit.length, 20);
    assert.deepEqual([0,4,8,12,16].map(i => edit.readUInt32BE(i)), [0,1,0,0,65536]);
    const media = boxes(one(sound, "mdia"));
    assert.equal(one(media,"hdlr").toString("ascii",8,12), "soun");
    const table = boxes(one(boxes(one(media,"minf")),"stbl"));
    const roll = one(table, "sgpd");
    assert.equal(roll.length, 18);
    assert.equal(roll.readUInt32BE(0), 1 << 24);
    assert.equal(roll.toString("ascii",4,8), "roll");
    assert.equal(roll.readUInt32BE(8), 2);
    assert.equal(roll.readUInt32BE(12), 1);
    assert.equal(roll.readInt16BE(16), -1);
    const empty = one(table, "sbgp");
    assert.equal(empty.length, 12);
    assert.equal(empty.readUInt32BE(0), 0);
    assert.equal(empty.toString("ascii",4,8), "roll");
    assert.equal(empty.readUInt32BE(8), 0);

    let groups = 0, packets = 0;
    for (const fragment of top.filter(b => b.type === "moof")) {
        for (const track of boxes(fragment.data).filter(b => b.type === "traf")) {
            const contents = boxes(track.data);
            if (one(contents, "tfhd").readUInt32BE(4) !== id) {
                assert.ok(!contents.some(b => b.type === "sbgp"));
                continue;
            }
            const count = one(contents, "trun").readUInt32BE(4);
            const map = one(contents, "sbgp");
            assert.ok(count > 0);
            assert.equal(map.length, 20);
            assert.equal(map.readUInt32BE(0), 0);
            assert.equal(map.toString("ascii",4,8), "roll");
            assert.equal(map.readUInt32BE(8), 1);
            assert.equal(map.readUInt32BE(12), count);
            assert.equal(map.readUInt32BE(16), 1);
            groups++;
            packets += count;
        }
    }
    assert.ok(groups > 0);
    assert.equal(packets, expectedPackets);
    return { groups, packets, media_time: 0, roll_distance: -1 };
}
