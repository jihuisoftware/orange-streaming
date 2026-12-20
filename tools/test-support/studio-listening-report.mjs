// Independently decode the fixed test-bar recordings. Each stage must
// retain a full-scale test pulse on the programme, including local mute.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

const [root, nativeRoot] = process.argv.slice(2);
assert.ok(root, "Specify the isolated clock test directory");
const tool = (name,args) => execFileSync(
    join(process.env.FFMPEG_BIN ?? "",name+(process.platform === "win32" ? ".exe" : "")),
    args,{maxBuffer:16*1024*1024});
const sampleRate=48000;
function verify(file, report, vertical) {
    const {streams,packets} = JSON.parse(tool("ffprobe",["-v","error","-show_packets","-show_streams",
        "-show_entries","stream=codec_name,width,height,r_frame_rate,sample_rate,channels:packet=codec_type,pts_time","-of","json",file]));
    const video=streams.find(s=>s.codec_name==="h264");
    const audio=streams.find(s=>s.codec_name==="aac");
    assert.deepEqual([video.width,video.height],vertical?[720,1280]:[1280,720]);
    assert.equal(video.r_frame_rate,report.fps+"/1");
    assert.equal(+audio.sample_rate,sampleRate);
    assert.equal(audio.channels,1);
    const ts = kind => packets.filter(p=>p.codec_type===kind).map(p=>+p.pts_time);
    const times = ts("video");
    const sound = ts("audio");
    const decode = args => tool("ffmpeg",["-nostdin","-v","error","-xerror","-i",file,...args,"-"]);
    const frames=decode(["-an","-vf","scale=8:8","-fps_mode","passthrough","-pix_fmt","gray","-f","rawvideo"]);
    assert.equal(frames.length/64,times.length);
    for(let i=0;i<times.length;i++) {
        assert.ok(Math.abs(times[i]-times[0]-i/report.fps)<0.002);
    }
    const pcm=decode(["-vn","-f","s16le"]);
    const first=Math.round((times[0]-sound[0])*sampleRate);
    const peak=(from,to)=>{
        const a=first+from,b=first+to;
        assert.ok(a>=0 && b<=pcm.length/2 && a<b);
        let value=0;
        for(let i=a;i<b;i++)value=Math.max(value,Math.abs(pcm.readInt16LE(2*i)));
        return value;
    };
    const peaks=report.stages.map(stage=>{
        const at=Math.ceil(stage.first/sampleRate)*sampleRate;
        assert.ok(at+1920<stage.last,"observation interval must include a complete pulse");
        const pulse=peak(at-1200,at+6000);
        assert.ok(pulse>=3000 && pulse<=6000,"programme pulse changed at "+at);
        assert.ok(peak(at+7800,at+20000)<=10,"unexpected audio between pulses");
        return pulse;
    });
    return {frames:times.length,pcm_samples:pcm.length/2,programme_peaks:peaks};
}
const trials=[];
for(const name of ["clock25","clock30",...(nativeRoot?["native-silent"]:[])]){
    const native=name==="native-silent";
    const dir=join(native?nativeRoot:root,name);
    const r=JSON.parse(readFileSync(join(dir,"result.json"),"utf8"));
    assert.equal(r.fps,name==="clock30"?30:25);
    assert.equal(r.native_silent,native);
    assert.equal(r.detached,true);
    assert.deepEqual(r.stages.map(s=>s.gain),native?[0]:[40,0,17,17,17]);
    assert.deepEqual(r.stages.map(s=>s.source_peak),native?[4096]:[4096,4096,4096,0,4096]);
    for(const s of r.stages) {
        assert.ok(s.count>=15 && s.last>s.first && s.picture_clock_p95_samples<=4800);
        assert.equal(s.output_peak,Math.floor(s.source_peak*s.gain/100));
    }
    const files=readdirSync(dir).filter(f=>/^Orange-\d+-\d+-\d+-\d+\.mp4$/.test(f));
    assert.equal(files.length,1);
    const recording=verify(join(dir,files[0]),r,false);
    const loopback=name==="clock30"?verify(join(dir,"vertical.flv"),r,true):undefined;
    trials.push({...r,recording,loopback});
}
console.log(JSON.stringify({sample_rate:sampleRate,stages:["initial","question","reduced","unrouted","restored"],trials},null,2));
