// Independent verifier for the controlled Windows release-to-speech exercise.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

const [root] = process.argv.slice(2);
assert.ok(root, "Specify the isolated ORANGE_OUTPUT_TEST_HOME");
const check = (exe,args) => execFileSync(join(process.env.FFMPEG_BIN ?? "",exe+(process.platform==="win32"?".exe":"")),args,{maxBuffer:128*1024*1024});
const pct = (values,p) => [...values].sort((a,b)=>a-b)[Math.ceil(p*values.length/100)-1];
function decodeFile(input){
    const {streams,packets}=JSON.parse(check("ffprobe",["-v","error","-show_streams","-show_packets",
        "-show_entries","stream=codec_name,width,height,r_frame_rate,sample_rate,channels,start_time:packet=codec_type,pts_time",
        "-of","json",input]));
    const video=streams.find(s=>s.codec_name==="h264");
    const audio=streams.find(s=>s.codec_name==="aac");
    assert.deepEqual([video.width,video.height,video.r_frame_rate],[1280,720,"25/1"]);
    assert.deepEqual([audio.sample_rate,audio.channels],["48000",1]);
    const decode = args=>check("ffmpeg",["-nostdin","-v","error","-xerror","-i",input,...args,"-"]);
    const pcm=decode(["-vn","-ac","1","-ar","48000","-f","s16le"]);
    const frames=decode(["-an","-vf","scale=8:8","-fps_mode","passthrough","-pix_fmt","gray","-f","rawvideo"]);
    assert.ok(frames.length%64===0 && Math.abs(frames.length/64/25-pcm.length/96000)<0.25);
    const offset=Math.round((+video.start_time - +audio.start_time)*48000);
    const peak=(begin,end)=>{
        begin+=offset;
        end+=offset;
        assert.ok(Number.isSafeInteger(begin) && Number.isSafeInteger(end) && end>begin && begin>=0 && end<=pcm.length/2);
        let highest=0;
        for(let i=begin;i<end;i++)highest=Math.max(highest,Math.abs(pcm.readInt16LE(i*2)));
        return highest;
    };
    const pts=packets.filter(p=>p.codec_type==="video").map(p=>Number(p.pts_time));
    assert.equal(pts.length,frames.length/64);
    for(let i=0;i<pts.length;i++)assert.ok(Math.abs(pts[i]-pts[0]-i/25)<.002,"discontinuous frame at "+i);
    return {frames,pcm,peak};
}
const actors = [];
let version, model, extended, threads;
const phases=["delivery_ms","first_clause_ms","synthesis_ms","playback_ms"];
const details=[...phases,"trimmed_samples","hold_ms"];
for (const actor of ["orange-duck","studio-fox","seed-san"]) {
    const dir=join(root,"f8-"+actor);
    const r=JSON.parse(readFileSync(join(dir,"timing.json"),"utf8"));
    version ??= r.version;
    model ??= r.model;
    if(extended===undefined){
        extended=Object.hasOwn(r,"threads");
        threads=r.threads;
    }
    assert.equal(Object.hasOwn(r,"threads"),extended);
    assert.equal(r.threads,threads);
    assert.equal(r.version,version);
    assert.equal(r.model,model);
    assert.equal(r.actor,actor);
    assert.equal(r.os,"windows");
    assert.equal(r.source,"synthetic Mandarin");
    assert.equal(r.rejected_stale,8);
    assert.ok([2,31].includes(r.samples.length));
    const files=readdirSync(dir).filter(name=>/^Orange-\d+-\d+-\d+-\d+\.mp4$/.test(name));
    assert.equal(files.length,1);
    const {frames,pcm,peak}=decodeFile(join(dir,files[0]));
    const stream=r.loopback ? decodeFile(join(dir,"f8.flv")) : null;
    const streamPeaks=[];
    let previous=0, priorSample=0;
    const direct=[], recognition=[], peaks=[];
    const rows=[], interrupts=[];
    for(let i=0;i<r.samples.length;i++){
        const s=r.samples[i];
        assert.ok(s.generation>previous && s.onset_sample_48k>priorSample);
        if(s.interruption){
            const t=s.interruption;
            assert.ok(t.generation>previous && t.generation<s.generation);
            assert.ok(Number.isSafeInteger(t.stop_us)&&t.stop_us>=0);
            assert.ok([0,144].includes(t.release_samples));
            assert.equal(typeof t.had_audio,"boolean");
            if(!t.had_audio)assert.equal(t.release_samples,0);
            assert.ok(t.silent_sample>priorSample && t.silent_sample+24000<s.onset_sample_48k);
            const start=t.silent_sample+12000, end=s.onset_sample_48k-9600;
            const filePeak=peak(start,end), streamPeak=stream?.peak(start,end);
            assert.ok(filePeak<=2 && (!stream || streamPeak<=2),"speech leaked between interrupted turns");
            interrupts.push([t.generation,t.stop_us,t.silent_sample,t.release_samples,t.had_audio,filePeak,streamPeak??null]);
        }
        previous=s.generation;
        priorSample=s.onset_sample_48k;
        assert.ok(s.transcription_ms>0 && s.onset_ms>=s.transcription_ms);
        const amplitude=peak(priorSample-2400,priorSample+9600);
        assert.ok(amplitude>650,actor+" missing speech at round "+(i+1));
        peaks.push(amplitude);
        if(stream){
            const seen=stream.peak(priorSample-2400,priorSample+9600);
            assert.ok(seen>650,actor+" missing receiver audio at round "+(i+1));
            streamPeaks.push(seen);
        }
        assert.equal(s.reviewed,i===r.samples.length-1);
        if(!s.reviewed){
            direct.push(s.onset_ms);
            recognition.push(s.transcription_ms);
        }
        assert.equal(s.direct_turns,direct.length);
        assert.equal(s.p50_ms,pct(direct,50));
        assert.equal(s.p95_ms,pct(direct,95));
        const row=[s.generation,s.transcription_ms,s.onset_ms,s.onset_sample_48k,amplitude];
        if(extended){
            for(const name of details)assert.ok(Number.isSafeInteger(s[name]) && s[name]>=0,name);
            assert.ok(s.hold_ms>=200 && s.hold_ms<30000 && s.trimmed_samples<=9600);
            assert.equal(phases.reduce((sum,name)=>sum+s[name],s.transcription_ms),s.onset_ms);
            row.push(...details.map(name=>s[name]));
        }
        rows.push(row);
    }
    assert.ok(r.review_pause>r.samples.at(-2).onset_sample_48k && r.review_pause+48000<priorSample);
    const before=peak(r.review_pause+9600,priorSample-9600);
    assert.ok(before<=2,"output before approval");
    const receiver=stream?{
        frames:stream.frames.length/64,pcm_samples:stream.pcm.length/2,verified_onsets:streamPeaks.length,
        minimum_onset_peak:Math.min(...streamPeaks),preapproval_peak:stream.peak(r.review_pause+9600,priorSample-9600),
    }:undefined;
    if(receiver){
        assert.ok(receiver.preapproval_peak<=2,"receiver has speech before approval");
        assert.equal(receiver.verified_onsets,r.samples.length);
    }
    const reviewed=rows.pop();
    const sounded=interrupts.filter(r=>r[4]).map(r=>r[1]);
    const interruption=interrupts.length?{
        columns:["generation","stop_us","silent_sample","release_samples","had_audio","gap_peak","receiver_gap_peak"],
        active:sounded.length,active_p95_us:sounded.length?pct(sounded,95):null,
        rows:interrupts,
    }:undefined;
    const [major,minor,patch]=version.split(".").map(Number);
    if(major>0 || minor>2 || (minor===2 && patch>=84)){
        assert.ok(interrupts.length>0 && interrupts.at(-1)[2]===r.review_pause,"review interruption is missing");
    }
    actors.push({actor,receiver,frames:frames.length/64,pcm_samples:pcm.length/2,rejected_stale:r.rejected_stale,
        interruption,
        direct_count:direct.length,transcription_p95_ms:pct(recognition,95),onset_p50_ms:pct(direct,50),onset_p95_ms:pct(direct,95),
        synthetic_3s_gate:direct.length===30?pct(direct,95)<=3000:null,preapproval_peak:before,
        phase_p95_ms:extended?Object.fromEntries(phases.map(name=>[name,pct(r.samples.slice(0,-1).map(s=>s[name]),95)])):undefined,
        minimum_onset_peak:Math.min(...peaks),direct:rows,reviewed});
}
console.log(JSON.stringify({version,model,threads,source:"Windows synthetic Mandarin, egui F8, local MP4",columns:["generation","transcription_ms","onset_ms","onset_sample_48k","decoded_peak",...(extended?details:[])],actors},null,2)
    .replace(/\[\s+\d+(?:,\s+\d+){4,10}\s+\]/g,s=>s.replace(/\s+/g,"")));
