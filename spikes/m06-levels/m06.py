import os, subprocess, time, resource
pw=[subprocess.Popen(["pw-cat","-p","tone.wav","--properties",f"application.name=spk{i}"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL) for i in range(6)]
time.sleep(2)
out=subprocess.run(["pactl","list","sink-inputs"],capture_output=True,text=True).stdout
ids=[];cur=None
for l in out.splitlines():
    if l.startswith("Sink Input #"): cur=l.split("#")[1]
    if 'application.name = "spk' in l: ids.append(cur)
sink=subprocess.run(["pactl","get-default-sink"],capture_output=True,text=True).stdout.strip()
print("streams",len(ids))
ps=[subprocess.Popen(["parec",f"--monitor-stream={i}","-d",sink+".monitor","--format=s16le","--channels=1","--rate=8000","--latency-msec=50"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL) for i in ids]
time.sleep(1)
def cpu(p): 
    f=open(f"/proc/{p.pid}/stat").read().split(")")[1].split(); return (int(f[11])+int(f[12]))/os.sysconf("SC_CLK_TCK")
a=sum(cpu(p) for p in ps); t=time.time(); time.sleep(10); b=sum(cpu(p) for p in ps)
print("6 parec monitors: %.2f%% of one core"%(100*(b-a)/(time.time()-t)))
for p in ps+pw: p.kill()
