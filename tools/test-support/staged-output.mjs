// Independent decoder and packet checks for the isolated staged-output test.
// No platform accounts. Never include a path, key or raw payload in the report.
import assert from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {join} from "node:path";
import {readFileSync, readdirSync, statSync} from "node:fs";

const root=process.argv[2];
assert.equal(process.argv.length,3);
const test=JSON.parse(readFileSync(join(root,"staged","verified.json"),"utf8"));
assert.equal(test.version,readFileSync("Cargo.toml","utf8").match(/^version = "([0-9.]+)"/m)[1]);
assert.ok(test.background_reopened && test.session_unchanged && test.stale_review_rejected);
assert.equal(test.connections_before_confirmation,0);
assert.equal(test.changes,5);
assert.deepEqual(test.selection_states,[[false,false],[true,false],[true,true],[false,false],[true,false]]);
const tool=name=>join(process.env.FFMPEG_BIN??"",name+(process.platform==="win32"?".exe":""));
const options={windowsHide:true,maxBuffer:16*1024*1024};

function inspect(dir,key,expected){
    const names=readdirSync(join(root,dir)).filter(n=>/^Orange-\d+-\d+-\d+-\d+\.mp4$/.test(n)).sort();
    assert.equal(names.length,expected);
    return names.map((name,n)=>{
        const file=join(root,dir,name);
        assert.ok(statSync(file).size<64*1024*1024);
        const {streams,packets}=JSON.parse(execFileSync(tool("ffprobe"),[
            "-v","error","-show_streams","-show_packets","-show_data_hash","sha256",
            "-show_entries","stream=codec_name,width,height,sample_rate,channels:packet=codec_type,pts_time,dts_time,flags,data_hash",
            "-of","json",file],options));
        const v=streams.find(s=>s.codec_name==="h264");
        const a=streams.find(s=>s.codec_name==="aac");
        assert.deepEqual([+a.sample_rate,a.channels],[48000,1]);
        assert.deepEqual([v.width,v.height],dir==="tall"?[720,1280]:[1280,720]);
        const track=kind=>packets.filter(p=>p.codec_type===kind);
        const video=track("video"),audio=track("audio");
        assert.equal(video.length,test[key][n].frames);
        assert.equal(audio.length,test[key][n].audio);
        assert.ok(video[0].flags.includes("K"));
        for(const [items,step] of [[video,1/25],[audio,1024/48000]]){
            items.forEach((p,i)=>{
                assert.match(p.data_hash,/^SHA256:[a-f0-9]{64}$/);
                assert.ok(Math.abs(+p.dts_time-items[0].dts_time-i*step)<0.002);
            });
        }
        execFileSync(tool("ffmpeg"),["-v","error","-xerror","-nostdin","-i",file,
            "-map","0:v:0","-map","0:a:0","-f","null","-"],options);
        return {video,audio};
    });
}

// Every delivered access unit must be a contiguous slice from its upstream.
// AAC may begin up to one frame later than the keyframe. Vertical video is
// independently encoded, so only its audio is compared with the local file.
function match(source,received,origin,compareVideo=true){
    function offset(left,right){
        const first=left.findIndex((p,i)=>i+right.length<=left.length &&
            p.data_hash===right[0].data_hash && right.every((r,n)=>r.data_hash===left[i+n].data_hash));
        assert.ok(first>=0,"downstream packet sequence not found");
        return first;
    }
    const firstAudio=offset(source.audio,received.audio);
    const audioOrigin=Math.round(1000*(source.audio[firstAudio].dts_time-received.audio[0].dts_time));
    const result={matched_audio:received.audio.length,first_audio:firstAudio,audio_origin_ms:audioOrigin};
    if(compareVideo){
        const firstVideo=offset(source.video,received.video);
        const start=Math.round(1000*source.video[firstVideo].pts_time);
        Object.assign(result,{matched_video:received.video.length,first_video:firstVideo,video_origin_ms:start});
        if(origin===undefined) origin=start;
        assert.ok(Math.abs(start-origin)<=1);
    }
    assert.ok(Number.isSafeInteger(origin)&&Math.abs(audioOrigin-origin)<=2);
    return result;
}
const [local]=inspect("staged","local",1);
const [wide,resumed]=inspect("wide","wide",2);
const [tall]=inspect("tall","tall",1);
const [onward]=inspect("onward","onward",1);
const routes={
    wide:match(local,wide,test.wide_origin_ms),
    tall:match(local,tall,test.tall_origin_ms,false),
    onward:match(wide,onward,test.onward_origin_ms),
    resumed:match(local,resumed,test.resumed_origin_ms)
};
assert.ok(routes.wide.video_origin_ms>=test.pre_roll_ms && test.pre_roll_ms>=3000);
assert.ok(routes.onward.video_origin_ms>=test.relay_pre_roll_ms && test.relay_pre_roll_ms>=1800);
const first=routes.wide.first_video, last=first+routes.wide.matched_video;
assert.ok(test.while_off_ms>=1300);
assert.ok(routes.resumed.first_video-last>=30,"missing interval before restart");
assert.ok(test.tall_origin_ms>test.wide_origin_ms && test.tall_origin_ms<last*40);
assert.ok(local.video.length*40>=test.duration_ms);
console.log(JSON.stringify({version:test.version,decoded_files:5,local_video:local.video.length,
    local_audio:local.audio.length,recording_only_frames:routes.resumed.first_video-last,routes}));
