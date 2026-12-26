// Compare the packaged worker with FFmpeg on an isolated loopback endpoint.
// A stderr timestamp is an observation time. It does not identify the peer's internal cause.
import {spawn,execFileSync} from "node:child_process";
import {randomBytes} from "node:crypto";
import {createServer} from "node:net";
import {once} from "node:events";
import {mkdirSync,writeFileSync} from "node:fs";
import {join,resolve} from "node:path";
import {setTimeout as delay} from "node:timers/promises";
import {createInterface} from "node:readline";
import assert from "node:assert/strict";
const [exe,dir]=process.argv.slice(2);
assert.ok(exe && dir, "请传入媒体进程和一个新目录");
const root=resolve(dir);
mkdirSync(root);
const tool=name=>process.env.FFMPEG_BIN?join(process.env.FFMPEG_BIN,name+(process.platform==="win32"?".exe":"")):name;
const host="127.0.0.1";
const options={cwd:root,windowsHide:true,env:{...process.env,LOCALAPPDATA:root,HOME:root}};
const start=(name,args)=>{
    const p=spawn(name,args,{...options,stdio:["pipe","pipe","pipe"]});
    p.done=once(p,"exit");
    p.stdout.resume();
    return p;
};
async function check(kind) {
    const srv=createServer();
    srv.listen(0,host);
    await once(srv,"listening");
    const endpoint="rtmp://"+host+":"+srv.address().port+"/live";
    const key=randomBytes(12).toString("hex"),url=endpoint+"/"+key;
    await new Promise(resolve=>srv.close(resolve));
    const file=join(root,kind+".flv");
    const observed=[];
    const listener=start(tool("ffmpeg"),["-nostdin","-nostats","-hide_banner","-loglevel","debug",
        "-listen","1","-probesize","32768","-analyzeduration","200000","-i",url,
        "-map","0:v:0","-map","0:a:0","-c","copy","-flush_packets","1","-f","flv",file]);
    const log=createInterface({input:listener.stderr});
    const closed=once(log,"close");
    let ready=false,source,stop;
    log.on("line",line=>{
        if(line.includes("Output #0"))ready=true;
        for(const [code,pattern] of [["demux_io",/Error during demuxing: I\/O error/i],
            ["demux_eof",/EOF while reading input|end of file/i],["delete_stream",/deleteStream/i],
            ["unpublish",/FCUnpublish|unpublish\.success/i],["eof_signal",/stream EOF|stream end/i]]) {
            if(pattern.test(line))observed.push({code,ms_from_request:stop===undefined?null:Math.round(performance.now()-stop)});
        }
    });
    try{
        await delay(400);
        if(kind==="reference"){
            source=start(tool("ffmpeg"),["-nostats","-v","error","-re","-f","lavfi","-i","testsrc2=size=320x180:rate=25",
                "-f","lavfi","-i","sine=frequency=997:sample_rate=48000","-c:v","libx264","-preset","ultrafast",
                "-tune","zerolatency","-g","25","-c:a","aac","-b:a","96k","-f","flv",url]);
        }else{
            source=start(resolve(exe),[]);
            source.stdin.write(JSON.stringify({listen:"127.0.0.1:0",app:"live",stream_key:"unused",
                test_pattern:{tone:true},destinations:[{id:"local",server:endpoint,stream_key:key,canvas:"landscape"}]})+"\n");
        }
        source.stderr.resume();
        const deadline=performance.now()+10000;
        while(!ready){
            assert.ok(performance.now()<deadline && source.exitCode===null && listener.exitCode===null,"接收端未就绪");
            await delay(30);
        }
        await delay(3000);
        assert.equal(listener.exitCode,null);
        assert.equal(source.exitCode,null);
        stop=performance.now();
        source.stdin.write(kind==="reference"?"q\n":JSON.stringify({command:"shutdown"})+"\n");
        const results=await Promise.race([Promise.all([source.done,listener.done,closed]),delay(11000,null,{ref:false})]);
        assert.ok(results,"下播或接收收尾超时");
        const elapsed=Math.round(performance.now()-stop);
        const {streams}=JSON.parse(execFileSync(tool("ffprobe"),["-v","error","-count_frames","-show_streams","-of","json",file],options));
        const count=codec=>Number(streams.find(s=>s.codec_name===codec)?.nb_read_frames);
        const summary={kind,stop_ms:elapsed,source_exit:results[0][0],receiver_exit:results[1][0],
            video_frames:count("h264"),audio_frames:count("aac"),observed};
        console.log(JSON.stringify(summary));
        assert.equal(summary.source_exit,0);
        assert.equal(summary.receiver_exit,0);
        assert.ok(summary.video_frames>=65 && summary.audio_frames>100);
        assert.ok(observed.every(e=>e.ms_from_request!==null),"下播前捕获到接收异常或结束信号");
        return summary;
    }finally{
        for(const child of [source,listener])if(child&&child.exitCode===null)child.kill();
    }
}
const results=[await check("reference"),await check("worker")];
writeFileSync(join(root,"comparison.json"),JSON.stringify(results,null,2)+"\n",{flag:"wx"});
