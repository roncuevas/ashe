import re,subprocess,sys,os,hashlib
out=sys.argv[1]; files=subprocess.check_output(['git','ls-files'],text=True).split()
lit=re.compile(r'//[^\n]*|/\*.*?\*/|\'(?:\\.|[^\\\'])\'|b?r(#*)"(.*?)"\1|b?"((?:\\.|[^"\\])*)"',re.S)
def unescape(b):
    b=re.sub(r'\\\n\s*','',b)
    return re.sub(r'\\(u\{[0-9a-fA-F]+\}|x..|.)',lambda m:{'n':'\n','t':'\t','r':'\r','0':'\0','\\':'\\','"':'"',"'":"'"}.get(m.group(1),m.group(0)),b,flags=re.S)
seen=set(); n=0; a=0
for f in files:
    if f.endswith('.ashe'):
        src=[open(f,errors='ignore').read()]; a+=1
    elif f.endswith('.rs'):
        src=[]
        for m in lit.finditer(open(f,errors='ignore').read()):
            b=m.group(2) if m.group(2) is not None else (unescape(m.group(3)) if m.group(3) is not None else None)
            if b and '\n' in b and re.search(r'\b(fn|struct|enum|protocol) \w',b): src.append(b)
    else: continue
    for i,b in enumerate(src):
        h=hashlib.sha1(b.encode()).hexdigest()
        if h in seen: continue
        seen.add(h); n+=1
        open(os.path.join(out,f.replace('/','__')+f'__{i}.ashe'),'w').write(b)
print('ashe files',a,'distinct sources',n)
