// Independent decode of a two-pass, four-item scene playlist. Inputs are
// disposable local test media. Emit only frame, packet and sample metrics.
import assert from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {join} from "node:path";
import {readFileSync,readdirSync} from "node:fs";

assert.ok(process.argv.length===3 || (process.argv.length===4 && process.argv[3]==="restored"));
const root=process.argv[2];
const version=readFileSync("Cargo.toml","utf8").match(/^version = "([0-9.]+)"/m)[1];
const tool=name=>join(process.env.FFMPEG_BIN??"",name+(process.platform==="win32"?".exe":""));
const options={windowsHide:true,maxBuffer:16*1024*1024,timeout:90000};
const colours=[[15,35,215],[15,215,30],[210,215,15],[210,30,215]];

function verify(fps){
    const dir=join(root,"playlist-"+fps);
    const result=JSON.parse(readFileSync(join(dir,"verified.json"),"utf8"));
    assert.equal(result.version,version);
    assert.equal(result.fps,fps);
    assert.equal(result.rounds,2);
    const restored=process.argv[3]==="restored";
    assert.equal(result.restored,restored);
    assert.equal(result.room,restored?(fps===25?2:3):1);
    assert.ok(result.same_connections && result.same_recording);
    assert.ok(result.before_detach===1 && result.after_rejoin>=4);
    assert.deepEqual(result.skipped_frames,[0,0]);
    const events=result.events;
    assert.equal(events.length,33);
    assert.equal(events.at(-1).phase,"complete");
    const block=48000/fps;
    assert.equal(result.clip_samples,116640);
    const clipFrames=Math.ceil(116640/block);
    const fade=400*48/block;
    const starts=[];
    for(let i=0;i<8;i++){
        const row=events.slice(4*i,4*i+4);
        assert.deepEqual(row.map(e=>e.phase),["loading","ready","triggered","applied"]);
        for(const e of row){
            assert.equal(e.index,1+i%4);
            assert.equal(e.target,(restored?2:11)+i%4);
            assert.equal(e.round,Math.floor(i/4)+1);
            assert.equal(e.run,1);
            assert.equal(e.sample_48k%block,0);
        }
        const start=row[2].sample_48k/block;
        const end=row[3].sample_48k/block;
        if(i>0)assert.equal(start-starts[i-1],i%4>=2?clipFrames:fps);
        assert.equal(end-start,i%4===2?fade:0);
        assert.equal(row[3].version,i+1);
        starts.push(start);
    }
    function inspect(file,portrait){
        const path=join(dir,file);
        const {streams,packets}=JSON.parse(execFileSync(tool("ffprobe"),[
            "-v","error","-show_streams","-show_packets","-show_data_hash","sha256","-show_entries",
            "stream=codec_name,width,height,sample_rate,channels:packet=codec_type,pts_time,dts_time,flags,data_hash",
            "-of","json",path
        ],options));
        const picture=streams.find(s=>s.codec_name==="h264"),sound=streams.find(s=>s.codec_name==="aac");
        assert.deepEqual([picture.width,picture.height],portrait?[720,1280]:[1280,720]);
        assert.deepEqual([Number(sound.sample_rate),sound.channels],[48000,1]);
        const video=packets.filter(p=>p.codec_type==="video");
        const audio=packets.filter(p=>p.codec_type==="audio");
        assert.ok(video[0].flags.includes("K"));
        for(const [track,seconds] of [[video,1/fps],[audio,1024/48000]]){
            for(const [i,p] of track.entries()){
                assert.match(p.data_hash,/^SHA256:[0-9a-f]{64}$/i);
                for(const ts of [p.pts_time,p.dts_time]){
                    assert.ok(Math.abs(Number(ts)-i*seconds)<0.0011,"unexpected timestamp at packet "+i);
                }
            }
        }
        const decode=args=>execFileSync(tool("ffmpeg"),["-v","error","-nostdin","-xerror","-i",path,...args,"-"],options);
        const rgb=decode(["-an","-vf","scale=8:8:flags=area","-fps_mode","passthrough","-pix_fmt","rgb24","-f","rawvideo"]);
        assert.equal(rgb.length,video.length*192);
        assert.ok(video.length>starts.at(-1)+fps);
        let maxError=0;
        for(let i=0;i<video.length;i++){
            const idx=starts.findLastIndex(frame=>i>=frame);
            let colour=idx<0?[215,30,15]:colours[idx%4];
            if(idx%4===2 && i-starts[idx]<fade){
                const mix=(i-starts[idx])/fade;
                colour=colour.map((v,k)=>colours[1][k]*(1-mix)+v*mix);
            }
            const pix=rgb.subarray(i*192,(i+1)*192);
            let error=0;
            for(let n=0;n<pix.length;n++)error=Math.max(error,Math.abs(pix[n]-colour[n%3]));
            assert.ok(error<=18,"unexpected colour in frame "+i+" at "+fps+" fps: "+error);
            maxError=Math.max(maxError,error);
        }
        const pcm=decode(["-vn","-f","s16le"]);
        const samples=pcm.length/2;
        const peak=(start,end)=>{
            assert.ok(end<=samples && end>start);
            let high=0;
            for(let i=start;i<end;i++)high=Math.max(high,Math.abs(pcm.readInt16LE(2*i)));
            return high;
        };
        const voice=[],quiet=[],fadeIn=[];
        for(const n of [0,4]){
            const [blue,green,yellow,purple]=starts.slice(n,n+4).map(frame=>frame*block);
            const stop=n===0?starts[4]*block:samples;
            // The same 2.43 s clip should start twice, including the
            // dissolve at EOF. Losing the second decoder must fail.
            quiet.push(peak(blue+7200,green-4800),peak(purple+7200,stop-4800));
            voice.push(peak(green+24000,green+48000),peak(yellow+24000,yellow+48000));
            fadeIn.push(peak(yellow+2400,yellow+4800));
        }
        assert.ok(voice.every(p=>p>2000) && quiet.every(p=>p<4));
        assert.ok(fadeIn.every(p=>p>60&&p<1800),"repeated clip did not fade in");
        return {video,audio,pcm,summary:{frames:video.length,aac:audio.length,
            max_colour_error:Math.round(maxError*100)/100,quiet,voice,fade_in:fadeIn}};
    }
    const recordings=readdirSync(dir).filter(n=>n.endsWith(".mp4"));
    assert.equal(recordings.length,1);
    const local=inspect(recordings[0],false),wide=inspect("wide.flv",false),tall=inspect("tall.flv",true);
    const same=(a,b)=>a.length===b.length && a.every((p,i)=>p.data_hash===b[i].data_hash);
    assert.ok(same(local.video,wide.video));
    for(const copy of [wide,tall]){
        assert.equal(copy.video.length,local.video.length);
        assert.ok(same(local.audio,copy.audio));
        assert.ok(local.pcm.equals(copy.pcm));
    }
    return {fps,room:result.room,restored,starts,clip_frames:clipFrames,fade_frames:fade,matched_pcm_samples:local.pcm.length/2,
        matched_wide_video_packets:wide.video.length,recording:local.summary,wide:wide.summary,tall:tall.summary};
}
console.log(JSON.stringify({version,decoded_files:6,playlists:[25,30].map(verify)}));
