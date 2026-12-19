import sys, os, glob, struct, json
sys.path.insert(0,'/home/user/JC2-Clean-Remaster/Tools')
import jc2arc
S='/tmp/claude-0/s/369473292985/scratchpad'
SRC='/home/user/JC2-Clean-Remaster/Bundle Textures (after the test)/dropzone'
CAP=int(sys.argv[1]) if len(sys.argv)>1 else 1024
pack={f.lower(): os.path.join(SRC,f) for f in os.listdir(SRC) if f.lower().endswith('.dds')}
names=jc2arc.load_names(S+'/gibbed/bin/projects/Just Cause 2/files')
ZLIB=(b'\x78\x01',b'\x78\x5e',b'\x78\x9c',b'\x78\xda')
bpb={b'DXT1':8,b'DXT3':16,b'DXT5':16}
def compatible(o,n):
    if n[:4]!=b'DDS ' or o[:4]!=b'DDS ': return False
    h0,w0=struct.unpack_from('<II',o,12); h1,w1=struct.unpack_from('<II',n,12)
    if h1*w0!=w1*h0 or h1<h0: return False
    if (struct.unpack_from('<I',o,28)[0]>1)!=(struct.unpack_from('<I',n,28)[0]>1): return False
    return o[84:88]==n[84:88]
def drop_top(x):
    h,w=struct.unpack_from('<II',x,12); m=struct.unpack_from('<I',x,28)[0]; b=bpb.get(x[84:88])
    if not b or m<=1: return None
    top=max(1,(w+3)//4)*max(1,(h+3)//4)*b
    nd=bytearray(x[:128]); struct.pack_into('<II',nd,12,h//2,w//2); struct.pack_into('<I',nd,28,m-1)
    struct.pack_into('<I',nd,20,max(1,(w//2+3)//4)*max(1,(h//2+3)//4)*b)
    return bytes(nd)+x[128+top:]
def capped(r):
    while max(struct.unpack_from('<II',r,12))>CAP:
        r2=drop_top(r)
        if r2 is None: return None
        r=r2
    return r
out=S+f'/chars_cap{CAP}'; os.makedirs(out,exist_ok=True); tot0=tot1=n=0
for tab in sorted(glob.glob(S+'/base_dl/game/**/*.tab',recursive=True)):
    f=open(tab[:-4]+'.arc','rb')
    for h,o,sz in jc2arc.read_tab(tab)[1]:
        nm=names.get(h,'')
        if not nm.startswith('exported/cdoll/') or os.path.exists(os.path.join(out,nm.split('/')[-1])): continue
        f.seek(o); d=f.read(sz)
        if not (d[4:8]==b'SARC' or d[:2] in ZLIB): continue
        raw,ents,comp,ver=jc2arc.sarc_read(d); files=[]; changed=0
        for e,a,b in ents:
            x=raw[a:a+b]; bn=e.split('/')[-1].lower()
            if x[:4]==b'DDS ' and bn in pack:
                r=open(pack[bn],'rb').read()
                if r!=x:
                    if bn.endswith('_nrm.dds') and r[84:88]==b'DXT5' and x[84:88]==b'DXT1': cand=r
                    elif compatible(x,r): cand=r
                    else: cand=None
                    if cand is not None:
                        c=capped(cand)
                        if c is not None and len(c)>=len(x) and max(struct.unpack_from('<II',c,12))>=max(struct.unpack_from('<II',x,12)): x=c; changed+=1
            files.append((e,x))
        if not changed: continue
        blob=jc2arc.sarc_write(files,comp,ver,struct.unpack_from('<I',raw,12)[0])
        r2,e2,_,_=jc2arc.sarc_read(blob); assert [(e,r2[p:p+q]) for e,p,q in e2]==files
        open(os.path.join(out,nm.split('/')[-1]),'wb').write(blob); tot0+=len(raw); tot1+=len(r2); n+=1
print(f'cap {CAP}: {n} character containers, unpacked {tot0/1e6:.0f} -> {tot1/1e6:.0f} MB')
