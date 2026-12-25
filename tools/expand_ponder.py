"""Translate scene instructions from the pinned Create MIT sources. Parse Java, never execute it.
Inputs: trace_ponder_source.py --all --ir output, extra PonderSourceIr GantryScenes::intro,
and Create 6.0.10-280 jar. Runtime text and geometry stay in the installed resource pack.
"""
import collections,json,sys,zipfile,re,hashlib
from pathlib import Path
import trace_ponder_source as tr
from trace_ponder_source import Env,kind,chain,UNKNOWN as U
ir=json.load(open(sys.argv[1]))
gantry=json.load(open(sys.argv[2]))['GantryScenes::intro']
census=json.loads(tr.CENSUS.read_text())
assert tr.sha(Path(sys.argv[3]))==census['sha256_create_binary']
jar=zipfile.ZipFile(sys.argv[3])
lang=json.loads(jar.read('assets/create/lang/en_us.json'))
dirs=dict(UP=(0,1,0),DOWN=(0,-1,0),NORTH=(0,0,-1),SOUTH=(0,0,1),WEST=(-1,0,0),EAST=(1,0,0))
def vec(v):return isinstance(v,tuple) and len(v)==3 and all(type(i) in (int,float) for i in v)
def plus(a,b):return tuple(x+y for x,y in zip(a,b))
def scale(v,n):return tuple(x*n for x in v)
def boxes(v):
 if vec(v):return [(v,v)]
 if isinstance(v,list) and all(isinstance(x,tuple) and len(x)==2 and all(map(vec,x)) for x in v):return v
 return []
def ev(n,e):
 k=kind(n)
 if not k:return U
 if k=='NEW_ARRAY':return [ev(x,e) for x in n.get('init') or []]
 if k=='PARENTHESIZED':return ev(n['expr'],e)
 if k=='CONDITIONAL_EXPRESSION':
  pred=ev(n['cond'],e)
  if type(pred)==bool:return ev(n['then'] if pred else n['else'],e)
 if k=='NEW_CLASS' and n['type']=='ItemStack' and n['args']:return ev(n['args'][0],e)
 v=tr.scalar(n,e)
 if v is not U:return v
 if k in ('FLOAT_LITERAL','DOUBLE_LITERAL'):return n['value']
 if k=='MEMBER_SELECT':
  name=n['member']
  if name=='length':
   x=ev(n['recv'],e)
   if isinstance(x,list):return len(x)
  if name=='trueAndFalse':return [True,False]
  if name in ('directions','horizontalDirections'):return list(dirs.values())[0 if name=='directions' else 2:]
  if name=='ZERO':return (0,0,0)
  return dirs.get(name,name)
 if k=='UNARY_MINUS':
  v=ev(n['expr'],e)
  if type(v) in (int,float):return -v
 if k in ('PLUS','MINUS','MULTIPLY','DIVIDE','EQUAL_TO','NOT_EQUAL_TO'):
  a,b=ev(n['left'],e),ev(n['right'],e)
  if U not in (a,b):
   if k=='EQUAL_TO':return a==b
   if k=='NOT_EQUAL_TO':return a!=b
   if k=='PLUS' and type(a)==type(b)==str:return a+b
   if type(a) in (int,float) and type(b) in (int,float):
    return {'PLUS':a+b,'MINUS':a-b,'MULTIPLY':a*b,'DIVIDE':a/b if b else U}[k]
 if k=='NEW_ARRAY':return [ev(x,e) for x in n.get('init') or []]
 if k=='NEW_CLASS' and n['type'] in ('BlockPos','Vec3'):return tuple(ev(x,e) for x in n['args'])
 if k!='METHOD_INVOCATION' or kind(n['callee'])!='MEMBER_SELECT':return U
 m=n['callee']['member'];r=n['callee']['recv'];a=[ev(x,e) for x in n['args']]
 base=ev(r,e)
 if m in ('asStack','getDefaultInstance','asItem','get','getDefaultState','defaultBlockState') and type(base)==str:return base
 if m=='of' and r.get('name')=='List':return a
 if m in ('at','of','position','fromTo','centerOf','topOf','blockSurface','ofCenter','ofBottomCenter'):
  p=a[0] if a and vec(a[0]) else tuple(a[:3])
  if not vec(p):return U
  if m in ('at','of'):return p
  if m=='position':return [(p,p)]
  if m=='fromTo':return [(p,a[1] if len(a)==2 else tuple(a[3:]))]
  if m=='topOf':return plus(p,(.5,1,.5))
  if m=='ofBottomCenter':return plus(p,(.5,0,.5))
  c=plus(p,(.5,)*3)
  if m=='blockSurface' and vec(a[-1]):return plus(c,scale(a[-1],.5))
  return c
 if m=='everywhere':return [((0,0,0),(63,63,63))]
 if m in ('layer','layersFrom') and a and type(a[0])==int:return [((0,a[0],0),(63,a[0] if m=='layer' else 63,63))]
 if m=='get' and isinstance(base,list) and a and type(a[0])==int and 0<=a[0]<len(base):return base[a[0]]
 if m=='add' and boxes(base) and a and boxes(a[0]):return boxes(base)+boxes(a[0])
 if vec(base):
  if m.upper() in dirs:return plus(base,scale(dirs[m.upper()],a[0] if a and type(a[0])==int else 1))
  if m in ('add','offset','relative'):
   if vec(tuple(a)):return plus(base,a)
   if a and vec(a[0]):return plus(base,scale(a[0],a[1] if len(a)>1 and type(a[1])==int else 1))
  if m=='getOpposite':return scale(base,-1)
  if m=='scale' and type(a[0]) in (int,float):return scale(base,a[0])
 return U

class Trace:
 def __init__(self,method,pinion):
  self.tick=0;self.events=[];self.roots={'scene','builder'};self.alias={};self.loops=0;self.omitted=0
  e=Env();e.values['pinion']=pinion
  self.walk(method['body'],e)
 def call(self,n,e):
  if kind(n)=='METHOD_INVOCATION':
   c=chain(n,self.roots)
   if not c:
    for x in n['args']:
     if chain(x,self.roots):self.call(x,e)
    return ev(n,e)
   ops=[(m,[ev(t,e) for t in args]) for m,args in c]
   if len(ops)==1 and ops[0][0] in ('world','overlay','effects'):return ops[0][0]
   i=int(ops[0][0] in ('world','overlay','effects','special') and len(ops)>1)
   op,args=ops[i]
   if op=='idle':
    if args and type(args[0])==int:self.tick+=max(0,args[0])
    else:self.omitted+=1
   else:self.events.append((self.tick,op,args,dict(ops[i+1:])))
   if op=='showIndependentSection':return args[0]
  return ev(n,e)
 def walk(self,n,e):
  if not n:return
  k=kind(n)
  if k=='BLOCK':
   inner=Env(e)
   for child in n['body']:
    if self.walk(child,inner):return True
  elif k=='VARIABLE':
   v=self.call(n['init'],e)
   if type(v)==str and v in ('world','effects','overlay'):self.roots.add(n['name'])
   e.values[n['name']]=v
  elif k=='EXPRESSION_STATEMENT':
   x=n['expr']
   if kind(x)=='ASSIGNMENT' and 'name' in x['to']:e.set(x['to']['name'],self.call(x['expr'],e))
   else:self.call(x,e)
  elif k=='CONTINUE':return True
  elif k=='IF':
   c=ev(n['cond'],e)
   if c is U:self.omitted+=1;return
   return self.walk(n['then'] if c else n['else'],Env(e))
  elif k=='FOR_LOOP':
   loop=Env(e)
   for x in n['init']:self.walk(x,loop)
   for _ in range(128):
    if ev(n['cond'],loop)!=True:break
    self.walk(n['body'],Env(loop))
    for x in n['update']:tr.Schedule.expression(self,x['expr'],loop)
   else:raise ValueError(n['line'])
  elif k=='ENHANCED_FOR_LOOP':
   a=ev(n['items'],e)
   if not isinstance(a,list):self.omitted+=1;return
   for x in a:
    loop=Env(e);loop.values[n['var']['name']]=x;self.walk(n['body'],loop)
 expression=tr.Schedule.expression
traces={}
for name,method in ir.items():
 if 'GantryScenes::intro' in name:method=gantry
 traces[name]=Trace(method,name.endswith('Pinion'))
base=['shaft/relay','shaft/encasing','clutch','gearshift','creative_motor','hand_crank','cog/small','deployer/redstone','powered_latch','powered_toggle_latch','cog/large','gearbox','gauges','analog_lever','chain_drive/relay','cog/speedup','water_wheel','pulse_extender','pulse_repeater','cog/encasing','large_water_wheel','gauges','fan/direction','sail','sail']
routes=collections.defaultdict(list); keys={}; new=[]; scenes=[]
for r in census['records']:
 path=r['template']; name=r['storyboard']; key=name,path
 if key not in keys:
  leaf=path[14:-4]
  if leaf in base:ix={'KineticsScenes::stressometer':21,'BearingScenes::sailFrame':24}.get(name,base.index(leaf))
  else:
   ix=len(base)+len(new);new.append(key)
  keys[key]=ix
 for subject in r['subjects']:
  if keys[key] not in routes[subject]:routes[subject].append(keys[key])
def f(x):return str(round(float(x),5))
def vf(p):return '['+','.join(map(f,p))+']'
def vi(p):return str(list(map(int,p)))
def area(a):return 'Area('+vi(a[0])+','+vi(a[1])+')'
def num(x):return type(x) in (int,float)
def itemid(v):
 if type(v)!=str:return ''
 k=v.lower()
 if (tr.ROOT/'data/create/horizon/item'/(k+'.json')).exists() or (tr.ROOT/'data/create/horizon/block'/(k+'.json')).exists():return 'create:'+k
 return 'minecraft:'+k if 'item.minecraft.'+k not in lang and re.fullmatch('[a-z_]+',k) else ''
out=['// Generated by tools/expand_ponder.py from Create 6.0.10-280 MIT. Text and NBT are resolved at playback.',
     'pub const SUBJECTS: &[(&str, &[usize])] = &[']
for k,ids in sorted(routes.items()):
 out.append(f'("{k}",&{ids}),')
out+= ['];','pub static EXTENDED: &[Story] = &[']
meta=[];stats=collections.Counter();missing=[]; stats_rows=[]
for name,path in new:
 t=traces[name]
 title=next(a[0] for _,op,a,_ in t.events if op=='title')
 assert 'create.ponder.'+title+'.header' in lang,title
 blob=jar.read('assets/create/'+path.split(':')[1]);nbt=tr.template_structure(blob)
 sx,sy,sz=nbt['size']; middle=(sx/2,min(sy/2,3),sz/2)
 cells={tuple(c['pos']):c for c in nbt['blocks'] if nbt['palette'][c['state']]['Name']!='minecraft:air'}
 steps=[];spoken=0;finish=t.tick;frames=set();visible=set();power={};pivots={};reveals=0
 def add(tick,code):
  steps.append((tick,code));stats[code.split('(')[0].split('{')[0]]+=1
 for pos,cell in cells.items():
  rpm=cell.get('nbt',{}).get('Speed',0)
  if num(rpm) and rpm:add(0,f'Spin({area((pos,pos))},{f(rpm)})')
 for at,op,a,c in t.events:
  x=a[0] if a else None
  if op=='showBasePlate':add(at,'Show(BASE,ABOVE)');visible.update(p for p in cells if p[1]==0)
  if op in ('showText','showOutlineWithText'):
   length=next((v for v in a if type(v)==int),60)
   if 'text' in c:
    spoken+=1;label='text_'+str(spoken)
   elif 'sharedText' in c and type(c['sharedText'][0])==str:label='shared.'+c['sharedText'][0]
   elif title=='chain_gearshift' and spoken==5:
    spoken+=1;label='text_6'
   else:continue
   full='create.ponder.'+('' if label.startswith('shared.') else title+'.')+label
   if full not in lang:continue
   pos=c.get('pointAt',[None])[0]
   if not vec(pos):pos=middle
   key='attachKeyFrame' in c
   if key:frames.add(at+6)
   color={'RED':'0xffff5d6c','GREEN':'0xff8cba51','BLUE':'0xff6886ee'}.get(str(c.get('colored',[None])[0]))
   tint='Some('+color+')' if color else 'None'
   add(at,f'Cue{{len:{length},key:"{label}",at:{vf(pos)},tint:{tint},keyframe:{str(key).lower()}}}')
   finish=max(finish,at+length)
  if op=='addKeyframe':frames.add(at)
  if op=='showControls' and vec(x) and len(a)>2 and num(a[2]):
   item=itemid(c.get('withItem',[None])[0])
   if 'rightClick' in c:add(at,f'RightClick{{len:{a[2]},item:"{item}",at:{vf(x)},down:{str(a[1]=="DOWN" or a[1]==dirs["DOWN"]).lower()}}}')
   elif item:add(at,f'RightItem({a[2]},{vf(x)},"{item}")')
   elif 'leftClick' in c:add(at,f'Click{{len:{a[2]},at:{vf(x)},sneak:{str("whileSneaking" in c).lower()}}}')
  if op in ('showSection','showSectionAndMerge','showIndependentSection','hideIndependentSection','hideSection'):
   d=a[1] if len(a)>1 and vec(a[1]) else (0,-1,0)
   for box in boxes(x):
    hide=op.startswith('hide')
    add(at,('Hide' if hide else 'Show')+'('+area(box)+','+vi(d)+')')
    if not hide:
     reveals+=1
     visible.update(p for p in cells if all(min(u,v)<=w<=max(u,v) for u,v,w in zip(*box,p)))
  if op=='rotateCameraY' and num(x):add(at,'CameraY('+f(x)+')')
  if op in ('indicateRedstone','indicateSuccess') and vec(x):add(at,('Redstone' if op=='indicateRedstone' else 'Success')+'('+vi(x)+')')
  if op=='setKineticSpeed' and len(a)>1 and num(a[1]):
   for box in boxes(x):add(at,f'Spin({area(box)},{f(a[1])})')
  if op=='moveSection' and len(a)==3 and vec(a[1]) and num(a[2]):
   for box in boxes(x):add(at,f'Shift({area(box)},{vf(a[1])},{int(a[2])})')
  if op=='configureCenterOfRotation' and len(a)==2 and vec(a[1]):
   for box in boxes(x):pivots[box]=a[1]
  if op=='rotateSection' and len(a)==5 and all(map(num,a[1:])):
   for box in boxes(x):
    if box in pivots:add(at,f'Turn({area(box)},{vf(a[1:4])},{vf(pivots[box])},{int(a[4])})')
  if op=='toggleRedstonePower':
   for box in boxes(x):
    power[box]=not power.get(box,False);add(at,f'Power({area(box)},{str(power[box]).lower()})')
 if not reveals or len(visible)<len(cells)*.35:
  missing.append(name)
  for y in sorted({p[1] for p in cells.keys()-visible}):
   add(5*y,f'Show(Area([0,{y},0],[63,{y},63]),BELOW)')
 labels=[k for k in lang if k.startswith('create.ponder.'+title+'.text_')]
 if len(labels)!=spoken:print('caption mismatch',name,title,spoken,len(labels))
 finish=max(finish, max([t for t,_ in steps]+[0])+16)
 out.append(f'Story{{id:"{title}",resource:"{path}",ticks:{finish},steps:&[')
 out.extend(f'Step({tick},Action::{code}),' for tick,code in sorted(steps,key=lambda s:s[0]))
 out.append(']},')
 meta.append(f'("{path}", "{title}") => Some(({vf(middle)}, {f(min(30,165/max(sx,sy,sz)))}, &{sorted(frames)})),')
 stats_rows.append([title,path,name,len(steps),spoken,finish,t.omitted,name in missing])
out+= ['];','pub fn extra_view(s:&Story)->Option<([f32;3],f32,&\'static [u16])>{match (s.resource,s.id){',*meta,'_=>None,}}']
(tr.ROOT/'src/ponder_extended.generated.rs').write_text('\n'.join(out)+'\n')
print('routes',len(routes),'extra',len(new),'actions',stats,'partial reveal',missing)
# Order and visible categories from AllCreatePonderTags. Filter aliases with no registered story.
if len(sys.argv)>4:
 source=Path(sys.argv[4]).read_text()
 source=re.sub('//[^\n]*','',source)
 tags=[]
 for key,body in re.findall(r'helper.registerTag\((\w+)\)(.*?);',source,re.S):
  if '.addToIndex()' not in body:continue
  icon=re.search(r'\.item\((\w+)\.(\w+)',body)
  if not icon:continue
  icon=('minecraft:' if icon[1] in ('Items','Blocks') else 'create:')+icon[2].lower()
  members=[]
  for chunk in re.findall(r'addToTag\('+key+r'\)(.*?);',source,re.S):
   for sym in re.findall(r'\.add\(All(?:Blocks|Items)\.(\w+)',chunk):
    item='create:'+sym.lower()
    if item in routes and item not in members:members.append(item)
  tags.append((key.lower(),icon,members))
  print(key,icon,len(members),members if key in ('KINETIC_SOURCES','REDSTONE') else '')
 (tr.ROOT/'src/ponder_tags.generated.rs').write_text('// Create MIT, AllCreatePonderTags\nconst TOPICS:&[(&str,&str,&[&str])]=&[\n'+''.join(f'("{key}","{icon}",&{json.dumps(ids)}),\n' for key,icon,ids in tags)+'];\n')
