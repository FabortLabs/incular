# A frame is right when the window's outer 8 px are red on all four sides and everything inside is blue.
import subprocess,sys,numpy as np
W,H=700,400
import json
# Decode one lossless frame at a time. The original predicates only compare
# bytes against positive thresholds, no subtraction or widening is needed.
source=subprocess.Popen(['ffmpeg','-loglevel','error','-i',sys.argv[1],'-f','rawvideo','-pix_fmt','rgb24','-'],stdout=subprocess.PIPE)
bad=[];sizes=[]
for i in range(700):
    raw=source.stdout.read(W*H*3)
    if not raw: break
    a=np.frombuffer(raw,np.uint8).reshape(H,W,3)
    green=(a[...,1]>200)&(a[...,0]<60)&(a[...,2]<60)
    ys,xs=np.where(~green)
    if len(ys)==0: bad.append((i,'no window'));sizes.append(None);continue
    t,b,l,r=ys.min(),ys.max()+1,xs.min(),xs.max()+1; w=a[t:b,l:r]; sizes.append((r-l,b-t))
    red=(w[...,0]>200)&(w[...,1]<60)&(w[...,2]<60); blue=(w[...,2]>200)&(w[...,0]<60)&(w[...,1]<60)
    e=4; ring=min(red[:e].mean(),red[-e:].mean(),red[:,:e].mean(),red[:,-e:].mean()); m=16; inner=blue[m:-m,m:-m].mean()
    if ring<.95 or inner<.98: bad.append((i,f'{r-l}x{b-t} ring {ring:.2f} inner {inner:.2f}'))
ch=sum(1 for a,b in zip(sizes,sizes[1:]) if a!=b)
assert source.wait(timeout=15)==0
print('QA_RESULT '+json.dumps(dict(app=sys.argv[2],mode=sys.argv[3],trial=int(sys.argv[4]),frames=len(sizes),changes=ch,wrong=len(bad),missing=sizes.count(None),examples=bad[:3],distinct=len(set(sizes)),small=sizes.count((300,100)),big=sizes.count((600,300)))))
assert len(sizes)>=360 and ch>=10 and len(bad)<len(sizes)*.95, 'reject an incomplete, static or blank capture'
