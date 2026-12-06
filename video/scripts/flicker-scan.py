#!/usr/bin/env python3
# Usage: python3 scripts/flicker-scan.py out/explainer.mp4  (needs ffmpeg and numpy)
# Flicker scan: a frame is suspicious if some 40x40 block differs from both neighbours
# much more than the neighbours differ from each other (a blink, not motion).
import sys, subprocess, numpy as np
path=sys.argv[1]; W,H=480,270
raw=subprocess.run(['ffmpeg','-v','error','-i',path,'-vf',f'scale={W}:{H}','-f','rawvideo','-pix_fmt','gray','-'],capture_output=True).stdout
fr=np.frombuffer(raw,np.uint8).reshape(-1,H,W).astype(np.int16)
B=10
def blocks(a): return np.abs(a).reshape(H//B,B,W//B,B).mean(axis=(1,3))
hits=[]
for i in range(1,len(fr)-1):
    a=blocks(fr[i]-fr[i-1]); b=blocks(fr[i+1]-fr[i]); c=blocks(fr[i+1]-fr[i-1])
    score=np.minimum(a,b)-c
    m=score.max()
    if m>6:
        y,x=np.unravel_index(score.argmax(),score.shape)
        hits.append((i,round(i/30,2),round(float(m),1),x*B*4,y*B*4))
print(len(fr),'frames')
for h in hits: print(*h)
