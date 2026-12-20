// Check the independent studio's fixed test sheets. The synthetic fixtures
// contain a Mandarin presenter and no microphones, music, or other audio.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [root,mode="script"]=process.argv.slice(2);
assert.ok(root && ["script","ai"].includes(mode),"请提供测试根目录及 script 或 ai");
const actors=mode==="ai"?["orange-duck"]:["orange-duck","studio-fox","seed-san"];
const tool=name=>join(process.env.FFMPEG_BIN??"",name+(process.platform==="win32"?".exe":""));
const results=[];
for(const actor of actors){
    const dir=join(root,"host-"+mode+"-"+actor);
    const r=JSON.parse(readFileSync(join(dir,"result.json"),"utf8"));
    assert.equal(r.reviewed,mode==="ai");
    assert.equal(r.actor,actor);
    const files=readdirSync(dir).filter(f=>/^Orange-\d+-\d+-\d+-\d+\.mp4$/.test(f));
    assert.equal(files.length,1);
    const file=join(dir,files[0]);
    const {streams,packets}=JSON.parse(execFileSync(tool("ffprobe"),[
        "-v","error","-show_packets","-show_streams","-show_entries",
        "stream=codec_name,width,height,sample_rate,channels,r_frame_rate:packet=codec_type,pts_time","-of","json",file
    ],{maxBuffer:8*1024*1024}));
    assert.ok(streams.some(s=>s.codec_name==="h264"&&s.r_frame_rate==="25/1"&&s.width===1280&&s.height===720));
    assert.ok(streams.some(s=>s.codec_name==="aac"&&s.channels===1&&+s.sample_rate===48000));
    const frames=packets.filter(p=>p.codec_type==="video");
    const origin=+frames[0].pts_time;
    frames.forEach((f,i)=>assert.ok(Math.abs(+f.pts_time-origin-i/25)<.002));
    const decode=(...args)=>execFileSync(tool("ffmpeg"),["-nostdin","-v","error","-xerror","-i",file,...args,"-"],{maxBuffer:32*1024*1024});
    const pcm=decode("-vn","-f","s16le");
    const audioOrigin=+packets.find(p=>p.codec_type==="audio").pts_time;
    const delta=Math.round((origin-audioOrigin)*48000);
    const peak=(start,end)=>{
        start+=delta;end+=delta;
        assert.ok(start>=0&&end>start&&end<=pcm.length/2);
        let highest=0;
        for(let n=start;n<end;n++)highest=Math.max(highest,Math.abs(pcm.readInt16LE(2*n)));
        return highest;
    };
    const a=r.script_takeover,b=r.script_return,c=r.insert_takeover,d=r.insert_return;
    for(const t of [a,b,c,d,r.insert])assert.ok(Number.isSafeInteger(t)&&t%1920===0);
    assert.ok(a<b&&b<r.insert&&r.insert<c&&c<d&&r.script_paused>r.cursor);
    // Leave 200 ms around changes to exclude encoder priming and AAC overlap.
    const margin=9600;
    const silence=[peak(4800,33600),peak(a+margin,b-margin),peak(c+margin,d-margin),peak(d+margin,d+28800)];
    if(r.reviewed) {
        const pausedAt=b+r.script_paused-r.cursor;
        silence.push(peak(pausedAt+margin,r.insert-margin));
    }
    const speech=[peak(a-48000,a),peak(b,b+48000),peak(r.insert,c)];
    for (const stop of [r.script_stop, r.insert_stop]) {
        assert.ok(stop.observed_ms < 3000 && stop.sample % 1920 === 0);
        silence.push(peak(stop.sample + margin, stop.sample + 28800));
        speech.push(peak(stop.sample - 48000, stop.sample - margin));
    }
    assert.ok(silence.every(n=>n<=2),JSON.stringify({actor,silence}));
    assert.ok(speech.every(n=>n>650),JSON.stringify({actor,speech}));
    // The fixed product segment paints a title over the yellow bar. In
    // the manual line there is only a caption. During takeover both vanish.
    const times=[a-19200,a+19200,b+19200,c-19200,c+19200,d+19200];
    const filter=times.map(t=>"eq(n\\,"+(t/1920)+")").join("+");
    const rgba=decode("-an","-vf","select="+filter+",scale=640:360:flags=area","-fps_mode","passthrough","-f","rawvideo","-pix_fmt","rgb24");
    assert.equal(rgba.length,times.length*640*360*3);
    const ink=times.map((_,i)=>{
        let title=0,caption=0;
        for(let y=36;y<62;y++)for(let x=82;x<120;x++){
            const p=(640*(360*i+y)+x)*3;
            if(rgba[p]<100&&rgba[p+1]<100&&rgba[p+2]<100)title++;
        }
        for(let y=284;y<312;y++)for(let x=66;x<212;x++){
            const p=(640*(360*i+y)+x)*3;
            if(rgba[p]>170&&rgba[p+1]>170&&rgba[p+2]>170)caption++;
        }
        return [title,caption];
    });
    assert.deepEqual(ink.map(([n])=>n>200),[true,false,true,false,false,false]);
    assert.deepEqual(ink.map(([,n])=>n>50),[true,false,true,true,false,false]);
    results.push({...r,frames:frames.length,silence,speech,ink});
    console.log(actor,frames.length,"frames, peaks",speech,"silent windows",silence);
}
writeFileSync(join(root,"verified-host-"+mode+".json"),JSON.stringify(results,null,2)+"\n");
