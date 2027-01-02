# gen.py <compiler> <seed> <how many>: functions with parameters and results of many depths.
# What `check` takes has to go through rustc.
import random,subprocess,sys,re,os
N,seed,many=sys.argv[1],int(sys.argv[2]),int(sys.argv[3]); R=random.Random(seed)
W='g%d_%s'%(seed,os.path.basename(N))
base=['&String','Vector<&String>','&Vector<&String>','Keep<&String>','&Keep<&String>','Team','&Team']
def ty(d):
    if d==0: return R.choice(base)
    i=ty(d-1)
    k=R.choice(['ref','ref','vec','keep','opt','pair','mut','two'])
    if k=='ref' : return i if i.startswith('&') and R.random()<.7 else '&'+par(i) if not i.startswith('&') else '&Vector<%s>'%i
    if k=='vec': return 'Vector<%s>'%i
    if k=='keep': return 'Keep<%s>'%i
    if k=='opt': return 'Option<%s>'%i if not i.startswith('Option') else 'Keep<%s>'%i
    if k=='pair': return '(%s, u8)'%i
    if k=='two': return 'Two<%s, %s>'%(i,R.choice(base))
    if k=='mut': return 'Keep<&mut %s>'%par(i.lstrip('&')) if not i.startswith('&mut') else i
def par(t): return t
# every way from a value of a type to a part of it: (expression, type)
def strip(t):
    return t[5:] if t.startswith('&mut ') else t[1:] if t.startswith('&') else t
def args(t):
    i=t.index('<'); s=t[i+1:-1]; out=[]; d=0; c=''
    for ch in s:
        if ch in '<(': d+=1
        if ch in '>)': d-=1
        if ch==',' and d==0: out.append(c.strip()); c=''
        else: c+=ch
    return out+[c.strip()]
def parts(e,t,d=0):
    out=[(e,t)]; s=strip(t)
    if d>4: return out
    if s.startswith('Vector<'): out+=parts(e+'[0]',args(s)[0],d+1)
    elif s.startswith('Keep<'): out+=parts(e+'.it',args(s)[0],d+1)
    elif s.startswith('Two<'): a=args(s); out+=parts(e+'.a',a[0],d+1)+parts(e+'.b',a[1],d+1)
    elif s.startswith('(') : out+=parts(e+'.0',s[1:-5],d+1)
    elif s=='Team' : out+=[(e+'.names','Channel<&String>')]
    return out
def lent(p):
    e,t=p
    return p if t.startswith('&') else ('&'+e,'&'+t)
def wrap(e,t):
    k=R.choice(['no','no','keep','vec','pair','some','two'])
    if k=='keep': return 'Keep { it: %s }'%e,'Keep<%s>'%t
    if k=='vec': return '[%s]'%e,'Vector<%s>'%t
    if k=='pair': return '(%s, 1)'%e,'(%s, u8)'%t
    if k=='some' and not t.startswith('Option'): return 'Some %s'%(e if re.fullmatch(r'[&\w.\[\]]+',e) else '('+e+')'),'Option<%s>'%t
    if k=='two': return 'Two { a: %s, b: %s }'%(e,e),'Two<%s, %s>'%(t,t)
    return e,t
def fun(i):
    t=ty(R.choice([1,1,2,2,3])); 
    p=R.choice(['','&','&mut ']) if not t.startswith('&') else ''
    pt=p+t; ps=parts('x',pt); kind=R.choice(['ret','ret','ret','two','push','held','mutheld','set','loop','fun','async'])
    e,rt=lent(R.choice(ps[1:] or ps))
    if rt.startswith('&mut'): rt='&'+rt[5:]; e='&'+e
    we,wt=wrap(e,rt)
    if kind=='async': return 'let async f%d (x: %s) : %s = %s'%(i,pt,wt,we)
    if kind=='ret': return 'let f%d (x: %s) : %s = %s'%(i,pt,wt,we)
    if kind=='two':
        y=R.choice([pt,wt]); ye=we.replace('x','y') if y==pt else 'y'
        return 'let f%d (x: %s) (y: %s) : %s =\n  if x0 () then %s else %s'%(i,pt,y,wt,we,ye)
    if kind=='push': return 'let f%d (out: &mut Vector<%s>) (x: %s) =\n  out.push %s'%(i,wt,pt,we if re.fullmatch(r'[&\w.\[\]]+',we) else '('+we+')')
    if kind=='held':
        ps=parts('h.it',pt); e,rt=lent(R.choice(ps[1:] or ps)); we,wt=wrap(e,rt)
        return 'let f%d (x: %s) : %s =\n  let h = Keep { it: x }\n  %s'%(i,pt,wt,we)
    if kind=='mutheld': return 'let f%d (mut x: %s) : %s =\n  let h = Keep { it: &mut x }\n  seen h\n  %s'%(i,pt,wt,we)
    if kind=='set': return 'let f%d (out: &mut Keep<%s>) (x: %s) =\n  out.it = %s'%(i,wt,pt,we)
    if kind=='loop':
        return 'let f%d (x: &Vector<%s>) (out: &mut Vector<%s>) =\n  for y in x\n    out.push %s'%(i,pt,wt,re.sub(r'\bx\b','y',we) if re.fullmatch(r'[&\w.\[\]]+',we) else '('+re.sub(r'\bx\b','y',we)+')')
    if kind=='fun': return 'let f%d (x: %s) : %s =\n  let g = fun () -> %s\n  g ()'%(i,pt,wt,we)
head='''struct Keep<T>
  it: T

struct Two<A, B>
  a: A
  b: B

struct Team
  names: Channel<&String>

let x0 () : bool = "zz".len == 3
let seen<T> (_: T) = ()
let any<T> () : T =
  let none: T? = None
  none.expect "never"
'''
fs=[fun(i) for i in range(many)]
run=lambda *a:subprocess.run(['nice',N,*a],capture_output=True,text=True,stdin=subprocess.DEVNULL)
from collections import Counter
why=Counter()
def name(f): return re.match(r'let (?:async )?(f\d+)',f)[1]
def use(f):
    h=re.match(r'let (?:async )?f\d+ (.*?)(?: : | =(?:\n| ))',f.replace('(mut ','('))
    ps=re.findall(r'\((\w+): ',f.split('\n')[0].split(' =')[0].replace('(mut ','('))
    sig=f.split('\n')[0].replace('(mut ','(')
    i=sig.index(' ')+1
    if sig.startswith('let async'): i=10
    i=sig.index(' ',i)+1; d=0; j=i
    while j<len(sig):
        if sig[j]=='(': d+=1
        if sig[j]==')': d-=1
        if d==0 and sig[j:j+3] in (' : ',' = ') or d==0 and sig[j:]==' =': break
        j+=1
    tys=sig[i:j][1:-1].split(') (')
    return 'let u_%s () =\n%s  seen (%s %s)'%(name(f),''.join('  let %s = any\n'%t for t in tys),name(f),' '.join(('&mut ' if ': &mut ' in t else '')+p for p,t in zip(ps,tys)))
def text(fs): return head+'\n'+'\n\n'.join(f+'\n\n'+use(f) for f in fs)+'\n\nlet main () =\n'+''.join('  u_%s\n'%name(f) for f in fs)+'  print "x"\n'
def write(fs): open(W+'.nz','w').write(text(fs))
for turn in range(12):
    write(fs); r=run('check',W+'.nz')
    lines=text(fs).split('\n'); err=r.stderr+r.stdout
    at=set(); own=None; of=[]
    for m in re.finditer(r"^(error\[([\w-]+)\].*)\n +--> [^:]+:(\d+)",err,re.M):
        l=min(int(m[3]),len(lines))-1
        while l>=0 and not lines[l].startswith('let '): l-=1
        n=re.match(r'let (?:async |u_)?(f\d+)',lines[l])
        if n: 
            if n[1] not in at: why[m[2]]+=1
            at.add(n[1])
    if not at: break
    fs=[f for f in fs if re.match(r'let (?:async )?(f\d+)',f)[1] not in at]
print(seed,len(fs),'accepted of',many,dict(why), 'check',run('check',W+'.nz').returncode)
if '-v' in sys.argv: print(err[:3000])
s=run('build','--rust',W+'.nz')
open(W+'.rs','w').write(s.stdout)
if s.returncode: print('no rust',s.stderr[:500])
r=subprocess.run(['nice','rustc','--edition','2024','--emit=metadata','-A','warnings','-o',W+'.rmeta',W+'.rs'],capture_output=True,text=True).stderr
rs=s.stdout.split('\n'); bad={}
for m in re.finditer(r"^(error.*)\n +--> [^:]+:(\d+)",r,re.M):
    l=int(m[2])-1
    while l>=0 and not re.match(r'(pub(\(crate\))? )?(async )?fn ',rs[l]): l-=1
    n=re.match(r'(?:pub(?:\(crate\))? )?(?:async )?fn (?:u_)?(f\d+)',rs[l]); bad.setdefault(n[1] if n else 'line %s %s'%(m[2],rs[l][:80]),(m[1],rs[l][:260]))
src={name(f):f for f in fs}
print(len(bad),'refused by rustc'); open(W+'.bad','w').write('\n'.join(sorted(bad)))
for k,(e,l) in list(bad.items())[:int(os.environ.get('SHOW','8'))]: print('---',k,e[:150]); print(src.get(k,'')); print('  ',l)
